use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Agreement, AgreementAsset, AgreementReceipt, AgreementReviewAction, AgreementWorkspace, CustomerConfirmation, CustomerPreparation, DispatchRoster, OrderCreateReceipt, OrderCreateSource, Person, RequestReceipt, ServiceError, ServicePort, TicketReference};
use crate::shared::{Row, SvcPort, View, epoch_at, error_line, fail_block, job_reload, join_bits, minor_label, retryable, scope_key, view};
use crate::jobs::{customer_timeline_href};
use crate::issue::{intent_key};

pub fn agreement_workspace_stale(error: &ServiceError) -> bool {
    matches!(error, ServiceError::Unavailable(message) if message == "malformed agreement workspace")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub code: String,
    pub name: String,
    pub currency: String,
    pub tax_registration: Option<String>,
    pub payment_terms_days: i64,
    pub credit_limit: String,
    pub key: String,
}

pub fn customer_terms_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: i64 = trimmed.parse().ok()?;
    if (0..=365).contains(&value) {
        Some(value)
    } else {
        None
    }
}

pub fn customer_draft_ok(
    prep: &CustomerPreparation,
    code: &str,
    name: &str,
    currency: &str,
    tax_registration: &str,
    terms: &str,
    credit_limit: &str,
) -> bool {
    customer_create_open(prep)
        && (1..=64).contains(&code.trim().encode_utf16().count())
        && (1..=200).contains(&name.trim().encode_utf16().count())
        && prep
            .currencies
            .iter()
            .any(|row| row.code == currency.trim())
        && tax_registration.trim().encode_utf16().count() <= 100
        && customer_terms_of(terms).is_some()
        && crate::port::credit_minor_of(credit_limit).is_some()
}

pub fn customer_create_open(prep: &CustomerPreparation) -> bool {
    prep.available
        && prep.can_create
        && prep
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestDraft {
    pub agreement_id: String,
    pub agreement_version: i64,
    pub title: String,
    pub issue: String,
    pub site: String,
    pub technician_id: String,
    pub scheduled_at: Option<i64>,
    pub key: String,
}

pub fn request_open(agreement: &Agreement) -> bool {
    agreement.can_request
}

pub fn request_scheduled_of(text: &str) -> Option<Option<i64>> {
    if text.trim().is_empty() {
        Some(None)
    } else {
        epoch_at(text.trim()).map(Some)
    }
}

pub fn request_draft_ok(
    workspace: &AgreementWorkspace,
    agreement_id: &str,
    technician_id: &str,
    title: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
) -> bool {
    workspace
        .agreements
        .iter()
        .find(|row| row.id == agreement_id.trim())
        .is_some_and(request_open)
        && (1..=400).contains(&technician_id.trim().encode_utf16().count())
        && (3..=160).contains(&title.trim().chars().count())
        && (3..=3000).contains(&issue.trim().chars().count())
        && (3..=300).contains(&site.trim().chars().count())
        && request_scheduled_of(scheduled).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderDraft {
    pub ticket_id: String,
    pub ticket_version: i64,
    pub customer_id: String,
    pub agreement_id: String,
    pub agreement_version: i64,
    pub asset_id: Option<String>,
    pub issue: String,
    pub site: String,
    pub technician_id: String,
    pub scheduled_at: Option<i64>,
    pub key: String,
}

pub fn order_create_open(source: &OrderCreateSource) -> bool {
    source.can_create_order
}

pub fn order_agreements_for<'a>(
    source: &'a OrderCreateSource,
    ticket: &TicketReference,
) -> Vec<&'a Agreement> {
    source
        .agreements
        .iter()
        .filter(|row| {
            request_open(row)
                && row.customer_id == ticket.customer_id
                && row.branch_id == ticket.branch_id
                && row.department_id == ticket.department_id
        })
        .collect()
}

pub fn order_assets_for<'a>(
    source: &'a OrderCreateSource,
    ticket: &TicketReference,
) -> Vec<&'a AgreementAsset> {
    source
        .assets
        .iter()
        .filter(|row| row.branch_id == ticket.branch_id)
        .collect()
}

pub fn order_asset_of(
    source: &OrderCreateSource,
    agreement: &Agreement,
    chosen: &str,
) -> Option<String> {
    if let Some(id) = &agreement.asset_id {
        return Some(id.clone());
    }
    let chosen = chosen.trim();
    if chosen.is_empty() || !source.can_use_asset_references {
        return None;
    }
    Some(chosen.to_owned())
}

pub fn order_draft_ok(
    source: &OrderCreateSource,
    people: &[Person],
    ticket_id: &str,
    agreement_id: &str,
    asset_pick: &str,
    technician_id: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
) -> bool {
    if !order_create_open(source) {
        return false;
    }
    let Some(ticket) = source
        .tickets
        .iter()
        .find(|row| row.id == ticket_id.trim())
    else {
        return false;
    };
    let Some(agreement) = order_agreements_for(source, ticket)
        .into_iter()
        .find(|row| row.id == agreement_id.trim())
    else {
        return false;
    };
    let asset_ok = match &agreement.asset_id {
        Some(id) => {
            let pick = asset_pick.trim();
            pick.is_empty() || pick == id
        }
        None => {
            let pick = asset_pick.trim();
            pick.is_empty()
                || (source.can_use_asset_references
                    && order_assets_for(source, ticket)
                        .iter()
                        .any(|row| row.id == pick))
        }
    };
    asset_ok
        && people
            .iter()
            .any(|row| row.id == technician_id.trim())
        && (3..=3000).contains(&issue.trim().chars().count())
        && (3..=300).contains(&site.trim().chars().count())
        && request_scheduled_of(scheduled).is_some()
}

pub fn customer_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("purchase-required") => {
            "Service customer preparation needs an active Service and Finance purchase for this company."
        }
        _ => "Ask a current Company Finance preparer to create the customer, then choose it in the service agreement.",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementDraft {
    pub branch_id: String,
    pub department_id: Option<String>,
    pub customer_id: String,
    pub asset_id: Option<String>,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub visit_rate_minor: i64,
    pub warranty_discount_bps: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementReviewDraft {
    pub id: String,
    pub action: AgreementReviewAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn agreement_review_replay_held(
    held: Option<&AgreementReviewDraft>,
    agreement_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == agreement_id) && error.is_some_and(retryable)
}

pub fn agreement_minor_of(text: &str) -> Option<i64> {
    crate::port::credit_minor_of(text).filter(|value| *value >= 0)
}

pub fn warranty_bps_of(text: &str) -> Option<i64> {
    agreement_minor_of(text).filter(|value| *value <= 10_000)
}

pub fn agreement_currency_of(ws: &AgreementWorkspace, customer_id: &str) -> String {
    ws.customers
        .iter()
        .find(|row| row.id == customer_id.trim())
        .map(|row| row.currency.clone())
        .unwrap_or_default()
}

pub fn agreement_branches(ws: &AgreementWorkspace) -> Vec<crate::port::AgreementNode> {
    ws.nodes
        .iter()
        .filter(|node| node.kind != "department")
        .cloned()
        .collect()
}

pub fn agreement_departments(ws: &AgreementWorkspace, branch_id: &str) -> Vec<crate::port::AgreementNode> {
    ws.nodes
        .iter()
        .filter(|node| node.kind == "department" && node.branch_id == branch_id.trim())
        .cloned()
        .collect()
}

pub fn agreement_assets(ws: &AgreementWorkspace, branch_id: &str) -> Vec<crate::port::AgreementAsset> {
    if !ws.can_use_asset_references {
        return Vec::new();
    }
    ws.assets
        .iter()
        .filter(|asset| asset.branch_id == branch_id.trim())
        .cloned()
        .collect()
}

pub fn agreement_create_open(ws: &AgreementWorkspace) -> bool {
    ws.can_create_agreement && !ws.customers.is_empty() && !agreement_branches(ws).is_empty()
}

#[allow(clippy::too_many_arguments)]
pub fn agreement_draft_ok(
    ws: &AgreementWorkspace,
    branch_id: &str,
    department_id: &str,
    customer_id: &str,
    asset_id: &str,
    title: &str,
    start_date: &str,
    end_date: &str,
    visit_rate: &str,
    warranty_percent: &str,
) -> bool {
    if !agreement_create_open(ws) {
        return false;
    }
    let branch = branch_id.trim();
    if !agreement_branches(ws).iter().any(|node| node.id == branch) {
        return false;
    }
    let department = department_id.trim();
    if ws.scope_department_id.is_some() {
        if department.is_empty()
            || !agreement_departments(ws, branch)
                .iter()
                .any(|node| node.id == department)
        {
            return false;
        }
    } else if !department.is_empty()
        && !agreement_departments(ws, branch)
            .iter()
            .any(|node| node.id == department)
    {
        return false;
    }
    let customer = customer_id.trim();
    if !ws.customers.iter().any(|row| row.id == customer) {
        return false;
    }
    let asset = asset_id.trim();
    if !asset.is_empty() && !agreement_assets(ws, branch).iter().any(|row| row.id == asset) {
        return false;
    }
    if !(3..=160).contains(&title.trim().encode_utf16().count()) {
        return false;
    }
    let start = start_date.trim();
    let end = end_date.trim();
    if !crate::port::count_date_ok(start) || !crate::port::count_date_ok(end) || end < start {
        return false;
    }
    agreement_minor_of(visit_rate).is_some() && warranty_bps_of(warranty_percent).is_some()
}

pub fn agreement_actions(agreement: &Agreement) -> Vec<AgreementReviewAction> {
    let mut out = Vec::new();
    if agreement.status == "draft" {
        if agreement.can_activate {
            out.push(AgreementReviewAction::Activate);
        }
        if agreement.can_reject {
            out.push(AgreementReviewAction::Reject);
        }
    } else if agreement.status == "active" && agreement.can_retire {
        out.push(AgreementReviewAction::Retire);
    }
    out
}

pub fn agreement_review_open(agreement: &Agreement) -> bool {
    !agreement_actions(agreement).is_empty()
}

pub fn agreement_review_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn agreement_row(agreement: &Agreement) -> Row {
    Row {
        id: agreement.id.clone(),
        title: agreement.title.trim().to_owned(),
        sub: join_bits(&[
            &agreement.customer_name,
            &agreement.start_date,
            &agreement.end_date,
            &agreement.currency,
        ]),
        tag: agreement.status.clone(),
    }
}

pub fn customer_replay_held(
    held: Option<&CustomerDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn request_replay_held(
    held: Option<&RequestDraft>,
    agreement_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.agreement_id == agreement_id) && error.is_some_and(retryable)
}

pub fn order_replay_held(
    held: Option<&OrderDraft>,
    ticket_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.ticket_id == ticket_id) && error.is_some_and(retryable)
}

pub fn agreement_replay_held(
    held: Option<&AgreementDraft>,
    customer_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.customer_id == customer_id) && error.is_some_and(retryable)
}

pub struct CustomerHandlers {
    pub code: Callback<String>,
    pub name: Callback<String>,
    pub currency: Callback<String>,
    pub tax: Callback<String>,
    pub terms: Callback<String>,
    pub credit: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_prep: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn customer_preparation_view(
    prep: View<CustomerPreparation>,
    code: &str,
    name: &str,
    currency: &str,
    tax: &str,
    terms: &str,
    credit: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CustomerConfirmation>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CustomerHandlers,
) -> Element {
    let customers_block = match &prep {
        View::Ready(current) if !current.customers.is_empty() => rsx! {
            div { class: "svc-form",
                for customer in current.customers.clone() {
                    p { key: "{customer.id}", class: "svc-muted", "{customer.code} · {customer.name} · {customer.currency}" }
                }
            }
        },
        _ => rsx! {},
    };
    rsx! {
        section { class: "svc-card", aria_label: "Service customers",
            h2 { class: "svc-h2", "Service customers" }
            p { class: "svc-muted", "Prepare a customer before drafting a service agreement. This uses the original Company Finance permissions." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.code} · {done.name} · {done.currency}" }
                    if done.status == "blocked" {
                        p { class: "svc-muted", "Blocked; unavailable for a new agreement." }
                    }
                    p { class: "svc-muted", "Choose this customer in the service agreement. Refresh to reload customers." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh customers" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            {customers_block}
            match prep {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(prep_error) => fail_block(prep_error, h.retry_prep),
                View::Ready(prep) => {
                    if !prep.available {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{customer_unavailable_text(prep.unavailable_reason.as_deref())}" }
                            }
                        }
                    } else if !prep.can_create {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Ask a current Company Finance preparer to create the customer, then choose it in the service agreement." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This customer has been prepared. Refresh to reload customers." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-code", "Customer code" }
                                    input {
                                        id: "svc-customer-code",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Customer code",
                                        value: "{code}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.code.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-name", "Customer name" }
                                    input {
                                        id: "svc-customer-name",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Customer name",
                                        value: "{name}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.name.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-currency", "Currency" }
                                    select {
                                        id: "svc-customer-currency",
                                        class: "svc-input",
                                        value: "{currency}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.currency.call(event.value()),
                                        option { value: "", "Choose a currency" }
                                        for row in prep.currencies.clone() {
                                            option { key: "{row.code}", value: "{row.code}", "{row.code} · {row.name}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-tax", "Tax registration" }
                                    input {
                                        id: "svc-customer-tax",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Tax registration (optional)",
                                        value: "{tax}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.tax.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-terms", "Payment terms (days)" }
                                    input {
                                        id: "svc-customer-terms",
                                        class: "svc-input",
                                        r#type: "number",
                                        min: "0",
                                        max: "365",
                                        value: "{terms}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.terms.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-credit", "Credit limit" }
                                    input {
                                        id: "svc-customer-credit",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "0",
                                        value: "{credit}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.credit.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !customer_draft_ok(prep, code, name, currency, tax, terms, credit)),
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Prepare customer" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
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
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh customers" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerPreparationScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}customer", scope_key(&holding_slug, &port));
    rsx! {
        CustomerPreparationBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn CustomerPreparationBodyView(port: SvcPort, holding_slug: String) -> Element {
    customer_preparation_body(port.0, holding_slug)
}

fn customer_preparation_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let prep = use_resource(move || {
        let p = first.clone();
        async move { p.get_customer_preparation().await }
    });
    let mut code_text = use_signal(String::new);
    let mut name_text = use_signal(String::new);
    let mut currency_pick = use_signal(String::new);
    let mut tax_text = use_signal(String::new);
    let mut terms_text = use_signal(|| "30".to_owned());
    let mut credit_text = use_signal(|| "0".to_owned());
    let mut customer_draft = use_signal(|| None::<CustomerDraft>);
    let mut customer_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            let current = customer_draft.read().clone();
            match current {
                Some(want) => p
                    .create_customer(
                        want.expected_version,
                        &want.context_key,
                        &want.code,
                        &want.name,
                        &want.currency,
                        want.tax_registration.as_deref(),
                        want.payment_terms_days,
                        &want.credit_limit,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_prep = prep.read();
    let prep_view = view((*got_prep).as_ref());
    let ready_prep = match &prep_view {
        View::Ready(current) if customer_create_open(current) => Some((*current).clone()),
        _ => None,
    };
    let currency_now = {
        let held = currency_pick.read().clone();
        match &prep_view {
            View::Ready(current)
                if current.currencies.iter().any(|row| row.code == held) =>
            {
                held
            }
            View::Ready(current) => current
                .currencies
                .first()
                .map(|row| row.code.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let retry_prep = Callback::new(move |_: ()| {
        let mut r = prep;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let customer_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = customer_draft.read().clone();
        let context_key = ready_prep
            .as_ref()
            .and_then(|prep| prep.context_key.clone())
            .unwrap_or_default();
        customer_replay_held(held.as_ref(), &context_key, error.as_ref())
    };
    let refresh = Callback::new(move |_: ()| {
        let mut r = prep;
        r.restart();
        customer_draft.set(None);
        customer_key_error.set(None);
        code_text.set(String::new());
        name_text.set(String::new());
        currency_pick.set(String::new());
        tax_text.set(String::new());
        terms_text.set("30".to_owned());
        credit_text.set("0".to_owned());
    });
    let handlers = CustomerHandlers {
        code: Callback::new(move |value: String| code_text.set(value)),
        name: Callback::new(move |value: String| name_text.set(value)),
        currency: Callback::new(move |value: String| currency_pick.set(value)),
        tax: Callback::new(move |value: String| tax_text.set(value)),
        terms: Callback::new(move |value: String| terms_text.set(value)),
        credit: Callback::new(move |value: String| credit_text.set(value)),
        submit: {
            let current_prep = ready_prep.clone();
            let currency_now = currency_now.clone();
            let replay_for_submit = customer_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if customer_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    customer_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_prep.clone() else {
                    return;
                };
                let code = code_text.read().clone();
                let name = name_text.read().clone();
                let tax = tax_text.read().clone();
                let terms = terms_text.read().clone();
                let credit = credit_text.read().clone();
                if !customer_draft_ok(&current, &code, &name, &currency_now, &tax, &terms, &credit)
                {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(days) = customer_terms_of(&terms) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    customer_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                customer_key_error.set(None);
                customer_draft.set(Some(CustomerDraft {
                    expected_version: 0,
                    context_key,
                    code: code.trim().to_owned(),
                    name: name.trim().to_owned(),
                    currency: currency_now.trim().to_owned(),
                    tax_registration: {
                        let trimmed = tax.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_owned())
                        }
                    },
                    payment_terms_days: days,
                    credit_limit: credit.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_created,
        retry_prep,
        dismiss: Callback::new(move |_: ()| {
            customer_draft.set(None);
            customer_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (customer_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (customer_draft.read().is_some() && created_pending, None, None),
    };
    let _ = holding_slug;
    rsx! {
        {customer_preparation_view(
            prep_view,
            &code_text.read().clone(),
            &name_text.read().clone(),
            &currency_now,
            &tax_text.read().clone(),
            &terms_text.read().clone(),
            &credit_text.read().clone(),
            saving,
            customer_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            customer_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct RequestHandlers {
    pub agreement: Callback<String>,
    pub technician: Callback<String>,
    pub title: Callback<String>,
    pub issue: Callback<String>,
    pub site: Callback<String>,
    pub scheduled: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_workspace: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn request_view(
    workspace: View<AgreementWorkspace>,
    roster: View<DispatchRoster>,
    agreement_pick: &str,
    technician_pick: &str,
    title: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
    saving: bool,
    locked: bool,
    saved: Option<&RequestReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: RequestHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service requests",
            h2 { class: "svc-h2", "Service requests" }
            p { class: "svc-muted", "Open a service request under an active agreement. It creates the intake ticket and the service order together for the chosen technician." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id} · {done.ticket_id}" }
                    p { class: "svc-muted", "Refresh to reload agreements." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match workspace {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(ws_error) => fail_block(ws_error, h.retry_workspace),
                View::Ready(current) => match roster {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                    View::Ready(current_roster) => {
                        let actionable: Vec<Agreement> = current
                            .agreements
                            .iter()
                            .filter(|row| request_open(row))
                            .cloned()
                            .collect();
                        if actionable.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No active agreement can take a new request. Activate an agreement covering today, then request service under it." }
                                }
                            }
                        } else if current_roster.people.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No eligible technician can be dispatched in this workspace yet." }
                                }
                            }
                        } else if saved.is_some() {
                            rsx! { p { class: "svc-muted", "This service request has been opened. Refresh to reload agreements." } }
                        } else {
                            rsx! {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-agreement", "Agreement" }
                                        select {
                                            id: "svc-request-agreement",
                                            class: "svc-input",
                                            value: "{agreement_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.agreement.call(event.value()),
                                            for row in actionable.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.title} · {row.customer_name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-technician", "Technician" }
                                        select {
                                            id: "svc-request-technician",
                                            class: "svc-input",
                                            value: "{technician_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.technician.call(event.value()),
                                            for row in current_roster.people.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-title", "Title" }
                                        input {
                                            id: "svc-request-title",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Request title",
                                            value: "{title}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.title.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-issue", "Issue" }
                                        input {
                                            id: "svc-request-issue",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "What is broken?",
                                            value: "{issue}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.issue.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-site", "Site" }
                                        input {
                                            id: "svc-request-site",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Service site",
                                            value: "{site}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.site.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-scheduled", "Scheduled (optional)" }
                                        input {
                                            id: "svc-request-scheduled",
                                            class: "svc-input",
                                            r#type: "datetime-local",
                                            value: "{scheduled}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.scheduled.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked && !request_draft_ok(current, agreement_pick, technician_pick, title, issue, site, scheduled)),
                                        onclick: move |_| h.submit.call(()),
                                        if saving { "Saving…" } else if locked { "Try again" } else { "Request service" }
                                    }
                                    if saving {
                                        span { class: "svc-muted", role: "status", "Saving…" }
                                    }
                                }
                            }
                        }
                    }
                },
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequestScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}request", scope_key(&holding_slug, &port));
    rsx! {
        RequestBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn RequestBodyView(port: SvcPort, holding_slug: String) -> Element {
    request_body(port.0, holding_slug)
}

fn request_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_agreement_workspace().await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut agreement_pick = use_signal(String::new);
    let mut technician_pick = use_signal(String::new);
    let mut title_text = use_signal(String::new);
    let mut issue_text = use_signal(String::new);
    let mut site_text = use_signal(String::new);
    let mut scheduled_text = use_signal(String::new);
    let mut request_draft = use_signal(|| None::<RequestDraft>);
    let mut request_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let created = use_resource(move || {
        let p = third.clone();
        async move {
            let current = request_draft.read().clone();
            match current {
                Some(want) => p
                    .create_request(
                        &want.agreement_id,
                        want.agreement_version,
                        &want.title,
                        &want.issue,
                        &want.site,
                        &want.technician_id,
                        want.scheduled_at,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_workspace = workspace.read();
    let workspace_view = view((*got_workspace).as_ref());
    let workspace_stale = matches!(&workspace_view, View::Fail(error) if agreement_workspace_stale(error));
    let got_roster = roster.read();
    let roster_view = view((*got_roster).as_ref());
    let agreement_now = {
        let held = agreement_pick.read().clone();
        match &workspace_view {
            View::Ready(current)
                if current
                    .agreements
                    .iter()
                    .any(|row| row.id == held && request_open(row)) =>
            {
                held
            }
            View::Ready(current) => current
                .agreements
                .iter()
                .find(|row| request_open(row))
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let technician_now = {
        let held = technician_pick.read().clone();
        match &roster_view {
            View::Ready(current) if current.people.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .people
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let ready_workspace = match &workspace_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let request_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = request_draft.read().clone();
        request_replay_held(held.as_ref(), &agreement_now, error.as_ref()) && !workspace_stale
    };
    let refresh = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
        let mut r = roster;
        r.restart();
        request_draft.set(None);
        request_key_error.set(None);
        agreement_pick.set(String::new());
        technician_pick.set(String::new());
        title_text.set(String::new());
        issue_text.set(String::new());
        site_text.set(String::new());
        scheduled_text.set(String::new());
    });
    let handlers = RequestHandlers {
        agreement: Callback::new(move |value: String| agreement_pick.set(value)),
        technician: Callback::new(move |value: String| technician_pick.set(value)),
        title: Callback::new(move |value: String| title_text.set(value)),
        issue: Callback::new(move |value: String| issue_text.set(value)),
        site: Callback::new(move |value: String| site_text.set(value)),
        scheduled: Callback::new(move |value: String| scheduled_text.set(value)),
        submit: {
            let current_workspace = ready_workspace.clone();
            let agreement_now = agreement_now.clone();
            let technician_now = technician_now.clone();
            let replay_for_submit = request_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if request_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    request_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let title = title_text.read().clone();
                let issue = issue_text.read().clone();
                let site = site_text.read().clone();
                let scheduled = scheduled_text.read().clone();
                if !request_draft_ok(
                    &current,
                    &agreement_now,
                    &technician_now,
                    &title,
                    &issue,
                    &site,
                    &scheduled,
                ) {
                    return;
                }
                let Some(agreement) = current
                    .agreements
                    .iter()
                    .find(|row| row.id == agreement_now)
                    .cloned()
                else {
                    return;
                };
                let Some(scheduled_at) = request_scheduled_of(&scheduled) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    request_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                request_key_error.set(None);
                request_draft.set(Some(RequestDraft {
                    agreement_id: agreement.id,
                    agreement_version: agreement.version,
                    title: title.trim().to_owned(),
                    issue: issue.trim().to_owned(),
                    site: site.trim().to_owned(),
                    technician_id: technician_now.trim().to_owned(),
                    scheduled_at,
                    key,
                }));
            })
        },
        refresh,
        retry: Callback::new(move |_: ()| {
            let mut r = created;
            r.restart();
        }),
        retry_workspace: {
            let stale = workspace_stale;
            Callback::new(move |_: ()| {
                if stale {
                    request_draft.set(None);
                    request_key_error.set(None);
                    agreement_pick.set(String::new());
                    technician_pick.set(String::new());
                    title_text.set(String::new());
                    issue_text.set(String::new());
                    site_text.set(String::new());
                    scheduled_text.set(String::new());
                }
                let mut w = workspace;
                w.restart();
            })
        },
        retry_roster: Callback::new(move |_: ()| {
            let mut r = roster;
            r.restart();
        }),
        dismiss: Callback::new(move |_: ()| {
            request_draft.set(None);
            request_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (request_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (request_draft.read().is_some() && created_pending, None, None),
    };
    let saved = if workspace_stale { None } else { saved };
    let create_error = if workspace_stale { None } else { create_error };
    let _ = holding_slug;
    rsx! {
        {request_view(
            workspace_view,
            roster_view,
            &agreement_now,
            &technician_now,
            &title_text.read().clone(),
            &issue_text.read().clone(),
            &site_text.read().clone(),
            &scheduled_text.read().clone(),
            saving,
            request_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            request_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct OrderHandlers {
    pub ticket: Callback<String>,
    pub agreement: Callback<String>,
    pub asset: Callback<String>,
    pub technician: Callback<String>,
    pub issue: Callback<String>,
    pub site: Callback<String>,
    pub scheduled: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_source: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn order_view(
    holding_slug: &str,
    source: View<OrderCreateSource>,
    roster: View<DispatchRoster>,
    ticket_pick: &str,
    agreement_pick: &str,
    asset_pick: &str,
    technician_pick: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
    saving: bool,
    locked: bool,
    saved: Option<&OrderCreateReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: OrderHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Create service order",
            h2 { class: "svc-h2", "Create service order" }
            p { class: "svc-muted", "Open a service order from an existing support case under a matching active agreement. The support case itself is not changed." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload support cases." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh support cases" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match source {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(source_error) => fail_block(source_error, h.retry_source),
                View::Ready(current) => match roster {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                    View::Ready(current_roster) => {
                        let ticket = current.tickets.iter().find(|row| row.id == ticket_pick);
                        let agreements: Vec<Agreement> = ticket
                            .map(|row| {
                                order_agreements_for(&current, row)
                                    .into_iter()
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default();
                        let agreement = agreements.iter().find(|row| row.id == agreement_pick);
                        if !order_create_open(&current) {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "Your role cannot create service orders from existing support cases." }
                                }
                            }
                        } else if current.tickets.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No eligible source case can take a new service order yet." }
                                }
                            }
                        } else if current_roster.people.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No eligible technician can be dispatched in this workspace yet." }
                                }
                            }
                        } else if agreement.is_none() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No active agreement matches this support case. Choose a case covered by an active agreement for the same customer, branch and department." }
                                }
                            }
                        } else if saved.is_some() {
                            rsx! { p { class: "svc-muted", "This service order has been created. Refresh to reload support cases." } }
                        } else {
                            let agreement_row = agreement.cloned().unwrap();
                            let assets: Vec<AgreementAsset> = ticket
                                .map(|row| {
                                    order_assets_for(&current, row)
                                        .into_iter()
                                        .cloned()
                                        .collect()
                                })
                                .unwrap_or_default();
                            let show_asset = current.can_use_asset_references
                                && agreement_row.asset_id.is_none();
                            rsx! {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-ticket", "Support case" }
                                        select {
                                            id: "svc-order-ticket",
                                            class: "svc-input",
                                            value: "{ticket_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.ticket.call(event.value()),
                                            for row in current.tickets.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.title}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-agreement", "Active agreement" }
                                        select {
                                            id: "svc-order-agreement",
                                            class: "svc-input",
                                            value: "{agreement_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.agreement.call(event.value()),
                                            for row in agreements.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.title} · {row.customer_name}" }
                                            }
                                        }
                                    }
                                    if let Some(href) = customer_timeline_href(holding_slug, &agreement_row.customer_id) {
                                        p { class: "svc-muted",
                                            a { href: "{href}", "Customer timeline" }
                                        }
                                    }
                                    if let Some(asset_code) = &agreement_row.asset_code {
                                        p { class: "svc-muted", "Covered asset: {asset_code}" }
                                    }
                                    if show_asset {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-order-asset", "Asset" }
                                            select {
                                                id: "svc-order-asset",
                                                class: "svc-input",
                                                value: "{asset_pick}",
                                                disabled: saving || locked,
                                                onchange: move |event| h.asset.call(event.value()),
                                                option { value: "", "No linked asset" }
                                                for row in assets.clone() {
                                                    option { key: "{row.id}", value: "{row.id}", "{row.code} · {row.name}" }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-technician", "Technician" }
                                        select {
                                            id: "svc-order-technician",
                                            class: "svc-input",
                                            value: "{technician_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.technician.call(event.value()),
                                            for row in current_roster.people.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-issue", "Issue" }
                                        input {
                                            id: "svc-order-issue",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "What is broken?",
                                            value: "{issue}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.issue.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-site", "Site" }
                                        input {
                                            id: "svc-order-site",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Service site",
                                            value: "{site}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.site.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-scheduled", "Scheduled (optional)" }
                                        input {
                                            id: "svc-order-scheduled",
                                            class: "svc-input",
                                            r#type: "datetime-local",
                                            value: "{scheduled}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.scheduled.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked && !order_draft_ok(&current, &current_roster.people, ticket_pick, agreement_pick, asset_pick, technician_pick, issue, site, scheduled)),
                                        onclick: move |_| h.submit.call(()),
                                        if saving { "Saving…" } else if locked { "Try again" } else { "Create service order" }
                                    }
                                    if saving {
                                        span { class: "svc-muted", role: "status", "Saving…" }
                                    }
                                }
                            }
                        }
                    }
                },
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh support cases" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrderCreateScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}order", scope_key(&holding_slug, &port));
    rsx! {
        OrderCreateBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn OrderCreateBodyView(port: SvcPort, holding_slug: String) -> Element {
    order_create_body(port.0, holding_slug)
}

fn order_create_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let source = use_resource(move || {
        let p = first.clone();
        async move { p.order_create_source().await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut ticket_pick = use_signal(String::new);
    let mut agreement_pick = use_signal(String::new);
    let mut asset_pick = use_signal(String::new);
    let mut technician_pick = use_signal(String::new);
    let mut issue_text = use_signal(String::new);
    let mut site_text = use_signal(String::new);
    let mut scheduled_text = use_signal(String::new);
    let mut order_draft = use_signal(|| None::<OrderDraft>);
    let mut order_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let created = use_resource(move || {
        let p = third.clone();
        async move {
            let current = order_draft.read().clone();
            match current {
                Some(want) => p
                    .create_order(
                        &want.ticket_id,
                        want.ticket_version,
                        &want.customer_id,
                        &want.agreement_id,
                        want.agreement_version,
                        want.asset_id.as_deref(),
                        &want.issue,
                        &want.site,
                        &want.technician_id,
                        want.scheduled_at,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_source = source.read();
    let source_view = view((*got_source).as_ref());
    let got_roster = roster.read();
    let roster_view = view((*got_roster).as_ref());
    let ticket_now = {
        let held = ticket_pick.read().clone();
        match &source_view {
            View::Ready(current) if current.tickets.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .tickets
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let agreement_now = {
        let held = agreement_pick.read().clone();
        match &source_view {
            View::Ready(current) => {
                let ticket = current.tickets.iter().find(|row| row.id == ticket_now);
                let eligible: Vec<&Agreement> = ticket
                    .map(|row| order_agreements_for(current, row))
                    .unwrap_or_default();
                if eligible.iter().any(|row| row.id == held) {
                    held
                } else {
                    eligible
                        .first()
                        .map(|row| row.id.clone())
                        .unwrap_or_default()
                }
            }
            _ => held,
        }
    };
    let asset_now = {
        let held = asset_pick.read().clone();
        match &source_view {
            View::Ready(current) => {
                let ticket = current.tickets.iter().find(|row| row.id == ticket_now);
                let agreement = current
                    .agreements
                    .iter()
                    .find(|row| row.id == agreement_now);
                let allowed = ticket.is_some()
                    && agreement.is_some_and(|row| row.asset_id.is_none())
                    && current.can_use_asset_references;
                if allowed
                    && ticket.is_some_and(|row| {
                        order_assets_for(current, row)
                            .iter()
                            .any(|asset| asset.id == held)
                    })
                {
                    held
                } else {
                    String::new()
                }
            }
            _ => held,
        }
    };
    let technician_now = {
        let held = technician_pick.read().clone();
        match &roster_view {
            View::Ready(current) if current.people.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .people
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let ready_source = match &source_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let ready_people = match &roster_view {
        View::Ready(current) => Some(current.people.clone()),
        _ => None,
    };
    let order_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = order_draft.read().clone();
        order_replay_held(held.as_ref(), &ticket_now, error.as_ref())
    };
    let refresh = Callback::new(move |_: ()| {
        let mut s = source;
        s.restart();
        let mut r = roster;
        r.restart();
        order_draft.set(None);
        order_key_error.set(None);
        ticket_pick.set(String::new());
        agreement_pick.set(String::new());
        asset_pick.set(String::new());
        technician_pick.set(String::new());
        issue_text.set(String::new());
        site_text.set(String::new());
        scheduled_text.set(String::new());
    });
    let handlers = OrderHandlers {
        ticket: Callback::new(move |value: String| ticket_pick.set(value)),
        agreement: Callback::new(move |value: String| agreement_pick.set(value)),
        asset: Callback::new(move |value: String| asset_pick.set(value)),
        technician: Callback::new(move |value: String| technician_pick.set(value)),
        issue: Callback::new(move |value: String| issue_text.set(value)),
        site: Callback::new(move |value: String| site_text.set(value)),
        scheduled: Callback::new(move |value: String| scheduled_text.set(value)),
        submit: {
            let current_source = ready_source.clone();
            let current_people = ready_people.clone();
            let ticket_now = ticket_now.clone();
            let agreement_now = agreement_now.clone();
            let asset_now = asset_now.clone();
            let technician_now = technician_now.clone();
            let replay_for_submit = order_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if order_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    order_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let (Some(current), Some(people)) = (current_source.clone(), current_people.clone())
                else {
                    return;
                };
                let issue = issue_text.read().clone();
                let site = site_text.read().clone();
                let scheduled = scheduled_text.read().clone();
                if !order_draft_ok(
                    &current,
                    &people,
                    &ticket_now,
                    &agreement_now,
                    &asset_now,
                    &technician_now,
                    &issue,
                    &site,
                    &scheduled,
                ) {
                    return;
                }
                let Some(ticket) = current
                    .tickets
                    .iter()
                    .find(|row| row.id == ticket_now)
                    .cloned()
                else {
                    return;
                };
                let Some(agreement) = current
                    .agreements
                    .iter()
                    .find(|row| row.id == agreement_now)
                    .cloned()
                else {
                    return;
                };
                let Some(scheduled_at) = request_scheduled_of(&scheduled) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    order_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                order_key_error.set(None);
                order_draft.set(Some(OrderDraft {
                    ticket_id: ticket.id,
                    ticket_version: ticket.version,
                    customer_id: ticket.customer_id,
                    agreement_id: agreement.id.clone(),
                    agreement_version: agreement.version,
                    asset_id: order_asset_of(&current, &agreement, &asset_now),
                    issue: issue.trim().to_owned(),
                    site: site.trim().to_owned(),
                    technician_id: technician_now.trim().to_owned(),
                    scheduled_at,
                    key,
                }));
            })
        },
        refresh,
        retry: Callback::new(move |_: ()| {
            let mut r = created;
            r.restart();
        }),
        retry_source: Callback::new(move |_: ()| {
            let mut s = source;
            s.restart();
        }),
        retry_roster: Callback::new(move |_: ()| {
            let mut r = roster;
            r.restart();
        }),
        dismiss: Callback::new(move |_: ()| {
            order_draft.set(None);
            order_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (order_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (order_draft.read().is_some() && created_pending, None, None),
    };
    rsx! {
        {order_view(
            &holding_slug,
            source_view,
            roster_view,
            &ticket_now,
            &agreement_now,
            &asset_now,
            &technician_now,
            &issue_text.read().clone(),
            &site_text.read().clone(),
            &scheduled_text.read().clone(),
            saving,
            order_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            order_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct AgreementHandlers {
    pub branch: Callback<String>,
    pub department: Callback<String>,
    pub customer: Callback<String>,
    pub asset: Callback<String>,
    pub title: Callback<String>,
    pub start: Callback<String>,
    pub end: Callback<String>,
    pub rate: Callback<String>,
    pub warranty: Callback<String>,
    pub review_id: Callback<String>,
    pub review_action: Callback<String>,
    pub review_reason: Callback<String>,
    pub submit_create: Callback<()>,
    pub submit_review: Callback<()>,
    pub refresh: Callback<()>,
    pub retry_create: Callback<()>,
    pub retry_review: Callback<()>,
    pub retry_workspace: Callback<()>,
    pub dismiss_create: Callback<()>,
    pub dismiss_review: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn agreement_view(
    holding_slug: &str,
    workspace: View<AgreementWorkspace>,
    branch: &str,
    department: &str,
    customer: &str,
    asset: &str,
    title: &str,
    start: &str,
    end: &str,
    rate: &str,
    warranty: &str,
    review_id: &str,
    review_action: &str,
    review_reason: &str,
    saving_create: bool,
    create_locked: bool,
    saved_create: Option<&AgreementReceipt>,
    create_error: Option<&ServiceError>,
    create_key_error: Option<&str>,
    saving_review: bool,
    review_locked: bool,
    saved_review: Option<&AgreementReceipt>,
    review_error: Option<&ServiceError>,
    review_key_error: Option<&str>,
    h: AgreementHandlers,
) -> Element {
    let (list_block, create_block, review_block) = match &workspace {
        View::Ready(current) => {
            let list = if current.agreements.is_empty() {
                rsx! { p { class: "svc-muted", "No service agreements yet." } }
            } else {
                rsx! {
                    for agreement in current.agreements.clone() {
                        p { key: "{agreement.id}", class: "svc-muted",
                            "{agreement.title} · {agreement.status} · {agreement.customer_name} · {agreement.start_date} to {agreement.end_date} · {minor_label(agreement.visit_rate_minor)} {agreement.currency}"
                            if let Some(href) = customer_timeline_href(holding_slug, &agreement.customer_id) {
                                " · "
                                a { href: "{href}", "Customer timeline" }
                            }
                        }
                    }
                }
            };
            let create = if !current.can_create_agreement {
                rsx! {
                    div { class: "svc-notice",
                        p { class: "svc-notice-title", "View only" }
                        p { class: "svc-muted", "Ask a current Company Finance administrator to draft service agreements." }
                    }
                }
            } else if current.customers.is_empty() {
                rsx! {
                    div { class: "svc-notice",
                        p { class: "svc-notice-title", "View only" }
                        p { class: "svc-muted", "Prepare a Service customer first, then draft the agreement for that customer." }
                    }
                }
            } else if saved_create.is_some() {
                rsx! { p { class: "svc-muted", "This agreement draft has been saved. Refresh to reload agreements." } }
            } else {
                rsx! {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-branch", "Branch" }
                            select {
                                id: "svc-agreement-branch",
                                class: "svc-input",
                                value: "{branch}",
                                disabled: saving_create || create_locked,
                                onchange: move |event| h.branch.call(event.value()),
                                for node in agreement_branches(current) {
                                    option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-department", "Department" }
                            select {
                                id: "svc-agreement-department",
                                class: "svc-input",
                                value: "{department}",
                                disabled: saving_create || create_locked,
                                onchange: move |event| h.department.call(event.value()),
                                if current.scope_department_id.is_none() {
                                    option { value: "", "No department" }
                                }
                                for node in agreement_departments(current, branch) {
                                    option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-customer", "Customer" }
                            select {
                                id: "svc-agreement-customer",
                                class: "svc-input",
                                value: "{customer}",
                                disabled: saving_create || create_locked,
                                onchange: move |event| h.customer.call(event.value()),
                                for row in current.customers.clone() {
                                    option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                }
                            }
                        }
                        if current.can_use_asset_references {
                            div { class: "svc-filter",
                                label { class: "svc-label", r#for: "svc-agreement-asset", "Asset" }
                                select {
                                    id: "svc-agreement-asset",
                                    class: "svc-input",
                                    value: "{asset}",
                                    disabled: saving_create || create_locked,
                                    onchange: move |event| h.asset.call(event.value()),
                                    option { value: "", "Any covered asset" }
                                    for row in agreement_assets(current, branch) {
                                        option { key: "{row.id}", value: "{row.id}", "{row.code} · {row.name}" }
                                    }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-currency", "Currency" }
                            input {
                                id: "svc-agreement-currency",
                                class: "svc-input",
                                r#type: "text",
                                value: "{agreement_currency_of(current, customer)}",
                                readonly: true,
                                disabled: true,
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-title", "Title" }
                            input {
                                id: "svc-agreement-title",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "Agreement title",
                                value: "{title}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.title.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-start", "Start" }
                            input {
                                id: "svc-agreement-start",
                                class: "svc-input",
                                r#type: "date",
                                value: "{start}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.start.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-end", "End" }
                            input {
                                id: "svc-agreement-end",
                                class: "svc-input",
                                r#type: "date",
                                value: "{end}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.end.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-rate", "Visit rate" }
                            input {
                                id: "svc-agreement-rate",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "0.00",
                                value: "{rate}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.rate.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-warranty", "Warranty discount (%)" }
                            input {
                                id: "svc-agreement-warranty",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "0",
                                value: "{warranty}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.warranty.call(event.value()),
                            }
                            p { class: "svc-muted", "0 = full rate; 100 = free while the linked asset is under warranty." }
                        }
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: saving_create || (!create_locked && !agreement_draft_ok(current, branch, department, customer, asset, title, start, end, rate, warranty)),
                            onclick: move |_| h.submit_create.call(()),
                            if saving_create { "Saving…" } else if create_locked { "Try again" } else { "Draft agreement" }
                        }
                        if saving_create {
                            span { class: "svc-muted", role: "status", "Saving…" }
                        }
                    }
                }
            };
            let actionable: Vec<Agreement> = current
                .agreements
                .iter()
                .filter(|row| agreement_review_open(row))
                .cloned()
                .collect();
            let selected = actionable.iter().find(|row| row.id == review_id).cloned();
            let review = if actionable.is_empty() {
                rsx! { p { class: "svc-muted", "No agreement is waiting for your review." } }
            } else if saved_review.is_some() {
                rsx! { p { class: "svc-muted", "This agreement decision has been saved. Refresh to reload agreements." } }
            } else {
                let selected_actions = selected
                    .as_ref()
                    .map(|row| agreement_actions(row))
                    .unwrap_or_default();
                let can_submit = selected
                    .as_ref()
                    .is_some_and(|row| row.can_review)
                    && selected_actions
                        .iter()
                        .any(|action| action.wire() == review_action)
                    && agreement_review_draft_ok(review_reason);
                rsx! {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-review-pick", "Agreement" }
                            select {
                                id: "svc-agreement-review-pick",
                                class: "svc-input",
                                value: "{review_id}",
                                disabled: saving_review || review_locked,
                                onchange: move |event| h.review_id.call(event.value()),
                                for row in actionable.clone() {
                                    option { key: "{row.id}", value: "{row.id}", "{row.title} · {row.status}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-review-action", "Decision" }
                            select {
                                id: "svc-agreement-review-action",
                                class: "svc-input",
                                value: "{review_action}",
                                disabled: saving_review || review_locked,
                                onchange: move |event| h.review_action.call(event.value()),
                                for action in selected_actions.clone() {
                                    option { key: "{action.wire()}", value: "{action.wire()}", "{action.label()}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-review-reason", "Reason" }
                            input {
                                id: "svc-agreement-review-reason",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "Review reason",
                                value: "{review_reason}",
                                disabled: saving_review || review_locked,
                                oninput: move |event| h.review_reason.call(event.value()),
                            }
                        }
                        if selected.as_ref().is_some_and(|row| !row.can_review) {
                            p { class: "svc-muted", "You cannot review this agreement. An independent reviewer must record the decision." }
                        }
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: saving_review || (!review_locked && !can_submit),
                            onclick: move |_| h.submit_review.call(()),
                            if saving_review { "Saving…" } else if review_locked { "Try again" } else { "Record decision" }
                        }
                        if saving_review {
                            span { class: "svc-muted", role: "status", "Saving…" }
                        }
                    }
                }
            };
            (list, create, review)
        }
        _ => (rsx! {}, rsx! {}, rsx! {}),
    };
    rsx! {
        section { class: "svc-card", aria_label: "Service agreements",
            h2 { class: "svc-h2", "Service agreements" }
            p { class: "svc-muted", "Draft a service agreement for independent review, then activate, reject or retire it from here." }
            if let Some(done) = saved_create {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload agreements." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss_create.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(done) = saved_review {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload agreements." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss_review.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = create_key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if let Some(key_error) = review_key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match workspace {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(ws_error) => fail_block(ws_error, h.retry_workspace),
                View::Ready(current) => rsx! {
                    div { class: "svc-form", {list_block} }
                    h3 { class: "svc-h3", "Draft service agreement" }
                    {create_block}
                    h3 { class: "svc-h3", "Agreement review" }
                    {review_block}
                    p { class: "svc-muted", "{current.agreements.len()} agreements" }
                },
            }
            if let Some(error) = create_error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                    }
                } else {
                    {fail_block(error, h.retry_create)}
                }
            }
            if let Some(error) = review_error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                    }
                } else {
                    {fail_block(error, h.retry_review)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AgreementScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}agreement", scope_key(&holding_slug, &port));
    rsx! {
        AgreementBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn AgreementBodyView(port: SvcPort, holding_slug: String) -> Element {
    agreement_body(port.0, holding_slug)
}

fn agreement_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_agreement_workspace().await }
    });
    let mut branch_pick = use_signal(String::new);
    let mut department_pick = use_signal(String::new);
    let mut customer_pick = use_signal(String::new);
    let mut asset_pick = use_signal(String::new);
    let mut title_text = use_signal(String::new);
    let mut start_text = use_signal(String::new);
    let mut end_text = use_signal(String::new);
    let mut rate_text = use_signal(|| "0".to_owned());
    let mut warranty_text = use_signal(|| "0".to_owned());
    let mut review_id_pick = use_signal(String::new);
    let mut review_action_pick = use_signal(String::new);
    let mut review_reason_text = use_signal(String::new);
    let mut create_draft = use_signal(|| None::<AgreementDraft>);
    let mut create_key_error = use_signal(|| None::<String>);
    let mut review_draft = use_signal(|| None::<AgreementReviewDraft>);
    let mut review_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            match create_draft.read().clone() {
                Some(want) => p
                    .create_agreement(
                        &want.branch_id,
                        want.department_id.as_deref(),
                        &want.customer_id,
                        want.asset_id.as_deref(),
                        &want.title,
                        &want.start_date,
                        &want.end_date,
                        &want.currency,
                        want.visit_rate_minor,
                        want.warranty_discount_bps,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let reviewed = use_resource(move || {
        let p = third.clone();
        async move {
            match review_draft.read().clone() {
                Some(want) => p
                    .agreement_review(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_workspace = workspace.read();
    let workspace_view = view((*got_workspace).as_ref());
    let workspace_stale = matches!(&workspace_view, View::Fail(error) if agreement_workspace_stale(error));
    let ready_workspace = match &workspace_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let branch_now = {
        let held = branch_pick.read().clone();
        match &ready_workspace {
            Some(current) if agreement_branches(current).iter().any(|node| node.id == held) => held,
            Some(current) => current
                .scope_branch_id
                .clone()
                .filter(|id| agreement_branches(current).iter().any(|node| &node.id == id))
                .or_else(|| agreement_branches(current).first().map(|node| node.id.clone()))
                .unwrap_or_default(),
            None => held,
        }
    };
    let department_now = {
        let held = department_pick.read().clone();
        match &ready_workspace {
            Some(current)
                if agreement_departments(current, &branch_now)
                    .iter()
                    .any(|node| node.id == held) =>
            {
                held
            }
            Some(current) => current
                .scope_department_id
                .clone()
                .filter(|id| {
                    agreement_departments(current, &branch_now)
                        .iter()
                        .any(|node| &node.id == id)
                })
                .unwrap_or_default(),
            None => held,
        }
    };
    let customer_now = {
        let held = customer_pick.read().clone();
        match &ready_workspace {
            Some(current) if current.customers.iter().any(|row| row.id == held) => held,
            Some(current) => current
                .customers
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            None => held,
        }
    };
    let asset_now = {
        let held = asset_pick.read().clone();
        match &ready_workspace {
            Some(current)
                if agreement_assets(current, &branch_now)
                    .iter()
                    .any(|row| row.id == held) =>
            {
                held
            }
            _ => String::new(),
        }
    };
    let review_now = {
        let held = review_id_pick.read().clone();
        match &ready_workspace {
            Some(current) => current
                .agreements
                .iter()
                .filter(|row| agreement_review_open(row))
                .find(|row| row.id == held)
                .cloned()
                .or_else(|| {
                    current
                        .agreements
                        .iter()
                        .filter(|row| agreement_review_open(row))
                        .next()
                        .cloned()
                }),
            None => None,
        }
    };
    let review_action_now = {
        let held = review_action_pick.read().clone();
        match &review_now {
            Some(row) if agreement_actions(row).iter().any(|a| a.wire() == held) => held,
            Some(row) => agreement_actions(row)
                .first()
                .map(|action| action.wire().to_owned())
                .unwrap_or_default(),
            None => held,
        }
    };
    let agreement_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = create_draft.read().clone();
        agreement_replay_held(held.as_ref(), &customer_now, error.as_ref()) && !workspace_stale
    };
    let agreement_review_locked_now = {
        let got = reviewed.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = review_draft.read().clone();
        let review_id = review_now
            .as_ref()
            .map(|row| row.id.clone())
            .unwrap_or_default();
        agreement_review_replay_held(held.as_ref(), &review_id, error.as_ref())
            && !workspace_stale
    };
    let retry_workspace = {
        let stale = workspace_stale;
        Callback::new(move |_: ()| {
            if stale {
                create_draft.set(None);
                create_key_error.set(None);
                review_draft.set(None);
                review_key_error.set(None);
                review_reason_text.set(String::new());
                branch_pick.set(String::new());
                department_pick.set(String::new());
                customer_pick.set(String::new());
                asset_pick.set(String::new());
                review_id_pick.set(String::new());
                review_action_pick.set(String::new());
            }
            let mut r = workspace;
            r.restart();
        })
    };
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_reviewed = Callback::new(move |_: ()| {
        let mut r = reviewed;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
        create_draft.set(None);
        create_key_error.set(None);
        review_draft.set(None);
        review_key_error.set(None);
        review_reason_text.set(String::new());
    });
    let handlers = AgreementHandlers {
        branch: Callback::new(move |value: String| {
            branch_pick.set(value);
            department_pick.set(String::new());
            asset_pick.set(String::new());
        }),
        department: Callback::new(move |value: String| department_pick.set(value)),
        customer: Callback::new(move |value: String| customer_pick.set(value)),
        asset: Callback::new(move |value: String| asset_pick.set(value)),
        title: Callback::new(move |value: String| title_text.set(value)),
        start: Callback::new(move |value: String| start_text.set(value)),
        end: Callback::new(move |value: String| end_text.set(value)),
        rate: Callback::new(move |value: String| rate_text.set(value)),
        warranty: Callback::new(move |value: String| warranty_text.set(value)),
        review_id: Callback::new(move |value: String| {
            review_id_pick.set(value);
            review_action_pick.set(String::new());
        }),
        review_action: Callback::new(move |value: String| review_action_pick.set(value)),
        review_reason: Callback::new(move |value: String| review_reason_text.set(value)),
        submit_create: {
            let current_workspace = ready_workspace.clone();
            let branch_now = branch_now.clone();
            let department_now = department_now.clone();
            let customer_now = customer_now.clone();
            let asset_now = asset_now.clone();
            let replay_for_submit = agreement_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if create_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    create_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let title = title_text.read().clone();
                let start = start_text.read().clone();
                let end = end_text.read().clone();
                let rate = rate_text.read().clone();
                let warranty = warranty_text.read().clone();
                if !agreement_draft_ok(
                    &current, &branch_now, &department_now, &customer_now, &asset_now, &title,
                    &start, &end, &rate, &warranty,
                ) {
                    return;
                }
                let (Some(minor), Some(bps)) =
                    (agreement_minor_of(&rate), warranty_bps_of(&warranty))
                else {
                    return;
                };
                let Some(key) = intent_key() else {
                    create_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                create_key_error.set(None);
                create_draft.set(Some(AgreementDraft {
                    branch_id: branch_now.trim().to_owned(),
                    department_id: {
                        let trimmed = department_now.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_owned())
                        }
                    },
                    customer_id: customer_now.trim().to_owned(),
                    asset_id: {
                        let trimmed = asset_now.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_owned())
                        }
                    },
                    title: title.trim().to_owned(),
                    start_date: start.trim().to_owned(),
                    end_date: end.trim().to_owned(),
                    currency: agreement_currency_of(&current, &customer_now)
                        .trim()
                        .to_uppercase(),
                    visit_rate_minor: minor,
                    warranty_discount_bps: bps,
                    key,
                }));
            })
        },
        submit_review: {
            let current_review = review_now.clone();
            let action_now = review_action_now.clone();
            let replay_for_submit = agreement_review_locked_now;
            let saved_for_submit = reviewed;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    review_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if review_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(row) = current_review.clone() else {
                    return;
                };
                let reason = review_reason_text.read().clone();
                let Some(action) = agreement_actions(&row)
                    .into_iter()
                    .find(|candidate| candidate.wire() == action_now)
                else {
                    return;
                };
                if !row.can_review || !agreement_review_draft_ok(&reason) {
                    return;
                }
                let Some(key) = intent_key() else {
                    review_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                review_key_error.set(None);
                review_draft.set(Some(AgreementReviewDraft {
                    id: row.id.clone(),
                    action,
                    expected_version: row.version,
                    reason: reason.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry_create: retry_created,
        retry_review: retry_reviewed,
        retry_workspace,
        dismiss_create: Callback::new(move |_: ()| {
            create_draft.set(None);
            create_key_error.set(None);
        }),
        dismiss_review: Callback::new(move |_: ()| {
            review_draft.set(None);
            review_key_error.set(None);
            review_reason_text.set(String::new());
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving_create, saved_create, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (create_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (create_draft.read().is_some() && created_pending, None, None),
    };
    let got_reviewed = reviewed.read();
    let reviewed_pending = *reviewed.state().read() == UseResourceState::Pending;
    let (saving_review, saved_review, review_error) = match (*got_reviewed).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (review_draft.read().is_some() && reviewed_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (review_draft.read().is_some() && reviewed_pending, None, None),
    };
    let saved_create = if workspace_stale { None } else { saved_create };
    let create_error = if workspace_stale { None } else { create_error };
    let saved_review = if workspace_stale { None } else { saved_review };
    let review_error = if workspace_stale { None } else { review_error };
    rsx! {
        {agreement_view(
            &holding_slug,
            workspace_view,
            &branch_now,
            &department_now,
            &customer_now,
            &asset_now,
            &title_text.read().clone(),
            &start_text.read().clone(),
            &end_text.read().clone(),
            &rate_text.read().clone(),
            &warranty_text.read().clone(),
            &review_now.as_ref().map(|row| row.id.clone()).unwrap_or_default(),
            &review_action_now,
            &review_reason_text.read().clone(),
            saving_create,
            agreement_replay_held_now,
            saved_create.as_ref(),
            create_error.as_ref(),
            create_key_error.read().as_deref(),
            saving_review,
            agreement_review_locked_now,
            saved_review.as_ref(),
            review_error.as_ref(),
            review_key_error.read().as_deref(),
            handlers,
        )}
    }
}
