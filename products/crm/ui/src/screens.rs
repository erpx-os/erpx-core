use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Activity, ActivityPage, CrmError, CrmPort, Lead, LeadPage,
};

const CSS: &str = include_str!("crm.css");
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
    Fail(&'a CrmError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, CrmError>>) -> View<'a, T> {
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

pub fn error_line(error: &CrmError) -> String {
    match error {
        CrmError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        CrmError::NotFound => "That record was not found.".to_owned(),
        CrmError::Unavailable(message) => message.clone(),
        CrmError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &CrmError) -> bool {
    matches!(
        error,
        CrmError::Unauthorized | CrmError::Unavailable(_)
    )
}

pub fn lead_row(lead: &Lead) -> Row {
    Row {
        id: lead.id.clone(),
        title: lead.title.clone(),
        sub: join_bits(&[&lead.contact_name, &lead.state]),
        amount: match lead.expected_minor {
            Some(minor) => money(minor, &lead.currency),
            None => String::new(),
        },
    }
}

pub fn activity_row(activity: &Activity) -> Row {
    Row {
        id: activity.id.clone(),
        title: activity.subject.clone(),
        sub: join_bits(&[&activity.kind, &activity.state]),
        amount: activity.due_date.clone(),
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

pub fn lead_rows(page: &LeadPage) -> Vec<Row> {
    page.items.iter().map(lead_row).collect()
}

pub fn activity_rows(page: &ActivityPage) -> Vec<Row> {
    page.items.iter().map(activity_row).collect()
}

pub fn find_lead<'a>(page: &'a LeadPage, id: &str) -> Option<&'a Lead> {
    page.items.iter().find(|lead| lead.id == id)
}

pub fn find_activity<'a>(page: &'a ActivityPage, id: &str) -> Option<&'a Activity> {
    page.items.iter().find(|activity| activity.id == id)
}

pub fn qualified_count(page: &LeadPage) -> usize {
    page.items
        .iter()
        .filter(|lead| lead.expected_minor.is_some())
        .count()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_lead(page: &LeadPage, id: &str) -> Pick {
    match find_lead(page, id) {
        Some(lead) => Pick::Show(lead.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_activity(page: &ActivityPage, id: &str) -> Pick {
    match find_activity(page, id) {
        Some(activity) => Pick::Show(activity.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn activities_lead(picked: &Option<String>) -> Option<String> {
    picked.clone()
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
        div { class: "crm-head",
            p { class: "crm-eyebrow", "CRM · {slug}" }
            h1 { class: "crm-title", "{title}" }
        }
    }
}

fn fail_block(error: &CrmError, retry: Callback<()>) -> Element {
    if *error == CrmError::Unauthorized {
        rsx! {
            div { class: "crm-signin", role: "alert",
                p { class: "crm-signin-title", "Sign-in required" }
                p { class: "crm-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "crm-btn crm-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "crm-load-error",
                p { class: "crm-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "crm-btn crm-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn lead_detail(lead: &Lead) -> Element {
    let expected = match lead.expected_minor {
        Some(minor) => money(minor, &lead.currency),
        None => "—".to_owned(),
    };
    rsx! {
        dl { class: "crm-fields",
            div { class: "crm-field", dt { "Title" } dd { "{lead.title}" } }
            div { class: "crm-field", dt { "Contact" } dd { "{lead.contact_name}" } }
            div { class: "crm-field", dt { "State" } dd { "{lead.state}" } }
            div { class: "crm-field", dt { "Owner" } dd { "{lead.owner_name}" } }
            div { class: "crm-field", dt { "Customer" } dd { "{lead.customer_name}" } }
            div { class: "crm-field", dt { "Expected" } dd { "{expected}" } }
            div { class: "crm-field", dt { "Due" } dd { "{lead.due_date}" } }
            div { class: "crm-field", dt { "Close" } dd { "{lead.close_date}" } }
        }
    }
}

fn activity_detail(activity: &Activity) -> Element {
    rsx! {
        dl { class: "crm-fields",
            div { class: "crm-field", dt { "Subject" } dd { "{activity.subject}" } }
            div { class: "crm-field", dt { "Kind" } dd { "{activity.kind}" } }
            div { class: "crm-field", dt { "Lead" } dd { "{activity.lead_title}" } }
            div { class: "crm-field", dt { "Owner" } dd { "{activity.owner_name}" } }
            div { class: "crm-field", dt { "Due" } dd { "{activity.due_date}" } }
            div { class: "crm-field", dt { "State" } dd { "{activity.state}" } }
            div { class: "crm-field", dt { "Outcome" } dd { "{activity.outcome}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "crm-empty",
            p { class: "crm-empty-title", "{title}" }
            p { class: "crm-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn CrmHome(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let leads = use_resource(move || {
        let p = first.clone();
        async move { p.list_leads(None).await }
    });
    let got = leads.read();
    let (lead_value, lead_caption) = tile(view((*got).as_ref()), |page: &LeadPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let (qual_value, qual_caption) = tile(view((*got).as_ref()), |page: &LeadPage| {
        (qualified_count(page), false)
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM home", &holding_slug)}
            section { class: "crm-tiles", aria_label: "CRM summary",
                div { class: "crm-tile",
                    span { class: "crm-tile-label", "Leads" }
                    span { class: "crm-tile-value", "{lead_value}" }
                    span { class: "crm-tile-caption", "{lead_caption}" }
                }
                div { class: "crm-tile",
                    span { class: "crm-tile-label", "Qualified" }
                    span { class: "crm-tile-value", "{qual_value}" }
                    span { class: "crm-tile-caption", "{qual_caption}" }
                }
            }
        }
    }
}

#[derive(Clone)]
struct ActivitiesPort(Arc<dyn CrmPort>);

impl PartialEq for ActivitiesPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn LeadActivities(port: ActivitiesPort, holding_slug: String, lead_id: String) -> Element {
    ActivityList(port.0, holding_slug, lead_id)
}

#[allow(non_snake_case)]
pub fn LeadList(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_leads(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_lead(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (lead_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let activities_id = activities_lead(&want);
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
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Leads", &holding_slug)}
            section { class: "crm-card", aria_label: "Leads",
                h2 { class: "crm-h2", "Leads" }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No leads yet" }
                        p { class: "crm-muted", "New leads will appear here as soon as they arrive." }
                    }
                }
                div { class: "crm-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "crm-row crm-row-active" } else { "crm-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &activities_id {
                section { class: "crm-card", aria_label: "Lead record",
                    h2 { class: "crm-h2", "Lead {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(lead)) => lead_detail(lead),
                        View::Ready(None) => not_found("Lead not found"),
                    }
                }
            }
            if let Some(id) = &activities_id {
                LeadActivities {
                    key: "{id}",
                    port: ActivitiesPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LeadRecord(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_lead(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Lead", &holding_slug)}
            section { class: "crm-card", aria_label: "Lead record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(lead)) => lead_detail(lead),
                    View::Ready(None) => not_found("Lead not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ActivityList(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    lead_id: String,
) -> Element {
    let first = port.clone();
    let want_lead = lead_id.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let want_lead = want_lead.clone();
        async move { p.list_activities(&want_lead).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_activity(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (activity_rows(page), None),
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
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Activities", &holding_slug)}
            section { class: "crm-card", aria_label: "Activities",
                h2 { class: "crm-h2", "Activities" }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No activities yet" }
                        p { class: "crm-muted", "New activities will appear here as soon as they arrive." }
                    }
                }
                div { class: "crm-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "crm-row crm-row-active" } else { "crm-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "crm-card", aria_label: "Activity record",
                    h2 { class: "crm-h2", "Activity {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(activity)) => activity_detail(activity),
                        View::Ready(None) => not_found("Activity not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ActivityRecord(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_activity(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Activity", &holding_slug)}
            section { class: "crm-card", aria_label: "Activity record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(activity)) => activity_detail(activity),
                    View::Ready(None) => not_found("Activity not found"),
                }
            }
        }
    }
}
