use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Asset, AssetDetailView, AssetPage, AssetsError, AssetsPort, ConditionRequest, FinanceOption,
    LinkFinanceRequest, PlaceRequest, RetireRequest, Work, WorkPage,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Custody {
    #[default]
    All,
    Named,
    Unnamed,
}

pub fn named(asset: &Asset) -> bool {
    !asset.custodian.trim().is_empty()
}

pub fn custody_label(asset: &Asset) -> String {
    if named(asset) {
        format!("Custodian named · {}", asset.custodian.trim())
    } else {
        "No custodian named".to_owned()
    }
}

pub fn custody_counts(page: &AssetPage) -> (usize, usize) {
    let named_count = page.items.iter().filter(|asset| named(asset)).count();
    (named_count, page.items.len() - named_count)
}

pub fn custody_assets<'a>(page: &'a AssetPage, filter: Custody) -> Vec<&'a Asset> {
    page.items
        .iter()
        .filter(|asset| match filter {
            Custody::All => true,
            Custody::Named => named(asset),
            Custody::Unnamed => !named(asset),
        })
        .collect()
}

pub fn named_detail(view: &AssetDetailView) -> bool {
    !view.custodian_id.trim().is_empty() || named(&view.asset)
}

pub fn place_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to assign custody in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to assign against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.condition == "unsafe" {
        return Some(
            "Resolve the unsafe condition before placing this asset.".to_owned(),
        );
    }
    if !matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return Some(format!(
            "Only available assets can be placed. This asset is {}.",
            view.asset.state
        ));
    }
    if view.people.is_empty() {
        return Some("No active people are available to assign as custodian.".to_owned());
    }
    None
}

pub fn place_input_error(
    placement: &str,
    custodian_id: &str,
    reason: &str,
) -> Option<&'static str> {
    if custodian_id.trim().is_empty() {
        Some("Choose a custodian.")
    } else if !(2..=200).contains(&placement.trim().chars().count()) {
        Some("Enter a placement between 2 and 200 characters.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn place_key(
    asset_id: &str,
    expected_version: i64,
    placement: &str,
    custodian_id: &str,
    reason: &str,
) -> String {
    let version = expected_version.to_string();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in [
        asset_id,
        version.as_str(),
        placement.trim(),
        custodian_id.trim(),
        reason.trim(),
    ] {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("assets-place-{hash:016x}")
}

pub fn retire_renewable(view: &AssetDetailView) -> bool {
    view.asset.state == "retirement_pending"
        && !view.actor_id.trim().is_empty()
        && view.retire_requester == view.actor_id
}

pub fn retire_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to request retirement in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return None;
    }
    if view.asset.state == "retirement_pending" {
        if retire_renewable(view) {
            return None;
        }
        return Some(
            "Only the original retirement requester can review and renew this pending request."
                .to_owned(),
        );
    }
    Some(format!(
        "Retirement cannot be requested for this asset. This asset is {}.",
        view.asset.state
    ))
}

pub fn approve_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to approve retirement in this workspace.".to_owned(),
        );
    }
    if !view.can_review {
        return Some(
            "You don't have permission to review retirements in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.state != "retirement_pending" {
        return Some("Retirement is not awaiting review for this asset.".to_owned());
    }
    if !view.actor_id.trim().is_empty()
        && !view.retire_requester.trim().is_empty()
        && view.retire_requester == view.actor_id
    {
        return Some("A different reviewer must approve this retirement.".to_owned());
    }
    None
}

pub fn retire_input_error(reason: &str) -> Option<&'static str> {
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn retire_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-retire-{nonce}"))
    } else {
        None
    }
}

pub fn condition_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to record condition in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.state == "retired" {
        return Some("A retired asset cannot receive a current condition.".to_owned());
    }
    None
}

pub fn condition_input_error(condition: &str, reason: &str) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a condition.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn condition_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-condition-{nonce}"))
    } else {
        None
    }
}

pub fn finance_candidate<'a>(
    view: &'a AssetDetailView,
    finance_asset_id: &str,
) -> Option<&'a FinanceOption> {
    view.finance_options
        .iter()
        .find(|option| option.id == finance_asset_id)
}

fn finance_label(option: &FinanceOption) -> String {
    join_bits(&[&option.asset_number, &option.name, &option.currency])
}

pub fn link_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_link_finance {
        return Some(
            "You don't have permission to link a Finance asset in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if !view.finance_asset_id.trim().is_empty() {
        return Some("The recorded Finance asset cannot be replaced.".to_owned());
    }
    if view.finance_options.is_empty() {
        return Some("No recognized Finance asset is available to link.".to_owned());
    }
    None
}

pub fn link_input_error(
    finance_asset_id: &str,
    finance_asset_version: i64,
    reason: &str,
) -> Option<&'static str> {
    if finance_asset_id.trim().is_empty() || finance_asset_version < 1 {
        Some("Choose a Finance asset.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn link_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-link-finance-{nonce}"))
    } else {
        None
    }
}

pub fn custody_row(asset: &Asset) -> Row {
    let label = custody_label(asset);
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&label, &asset.placement, &asset.state]),
        amount: String::new(),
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

fn custody_detail(asset: &Asset) -> Element {
    let status = if named(asset) {
        "Custodian named"
    } else {
        "No custodian named"
    };
    let who = if named(asset) {
        asset.custodian.trim()
    } else {
        "Not named on this record"
    };
    let placed = if asset.placement.trim().is_empty() {
        "Not placed"
    } else {
        asset.placement.trim()
    };
    rsx! {
        div { class: "ast-custody", aria_label: "Custody and assignment",
            h3 { class: "ast-h3", "Custody and assignment" }
            span {
                class: if named(asset) { "ast-badge" } else { "ast-badge ast-badge-open" },
                "{status}"
            }
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Custodian" } dd { "{who}" } }
                div { class: "ast-field", dt { "Placement" } dd { "{placed}" } }
                div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
            }
        }
    }
}

fn custody_detail_view(view: &AssetDetailView) -> Element {
    let asset = &view.asset;
    let has = named_detail(view);
    let status = if has {
        "Custodian named"
    } else {
        "No custodian named"
    };
    let who = if !asset.custodian.trim().is_empty() {
        asset.custodian.trim()
    } else if has {
        "Custodian recorded — name unavailable"
    } else {
        "Not named on this record"
    };
    let finance = if view.finance_asset_id.trim().is_empty() {
        "Not linked"
    } else {
        view.finance_asset_id.trim()
    };
    let placed = if asset.placement.trim().is_empty() {
        "Not placed"
    } else {
        asset.placement.trim()
    };
    rsx! {
        div { class: "ast-custody", aria_label: "Custody and assignment",
            h3 { class: "ast-h3", "Custody and assignment" }
            span {
                class: if has { "ast-badge" } else { "ast-badge ast-badge-open" },
                "{status}"
            }
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Custodian" } dd { "{who}" } }
                div { class: "ast-field", dt { "Placement" } dd { "{placed}" } }
                div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
                div { class: "ast-field", dt { "Finance asset" } dd { "{finance}" } }
                div { class: "ast-field", dt { "Version" } dd { "{view.version}" } }
            }
        }
    }
}

fn asset_detail_view(view: &AssetDetailView) -> Element {
    let asset = &view.asset;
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
        }
    }
}

#[derive(Clone)]
struct AssignPort(Arc<dyn AssetsPort>);

impl PartialEq for AssignPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn AssignCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    AssignCustody(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn AssignCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    let mut placement = use_signal(String::new);
    let mut custodian = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlaceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.place_asset(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let placement_now = placement.read().clone();
    let custodian_now = custodian.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        placement.set(String::new());
        custodian.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = place_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Assign custody",
                h3 { class: "ast-h3", "Assign custody" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Assign custody",
            h3 { class: "ast-h3", "Assign custody" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Assignment recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated custody detail." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Placing this asset records the custodian and placement. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-placement",
                    "Placement"
                    input {
                        id: "ast-placement",
                        class: "ast-input",
                        value: "{placement_now}",
                        oninput: move |event| placement.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-custodian",
                    "Custodian"
                    select {
                        id: "ast-custodian",
                        class: "ast-input",
                        value: "{custodian_now}",
                        onchange: move |event| custodian.set(event.value()),
                        option { value: "", "Choose a custodian" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-reason",
                    "Reason"
                    textarea {
                        id: "ast-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let placement_text = placement.read().clone();
                        let custodian_text = custodian.read().clone();
                        let reason_text = reason.read().clone();
                        match place_input_error(&placement_text, &custodian_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                validation.set(None);
                                let request = PlaceRequest {
                                    expected_version: view_for_submit.version,
                                    placement: placement_text.trim().to_owned(),
                                    custodian_id: custodian_text.trim().to_owned(),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: place_key(
                                        &view_for_submit.asset.id,
                                        view_for_submit.version,
                                        &placement_text,
                                        &custodian_text,
                                        &reason_text,
                                    ),
                                };
                                intent.set(Some(request));
                                let mut s = submit;
                                s.restart();
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record assignment" }
                }
            }
        }
    }
}

#[component]
fn RetireCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
) -> Element {
    RetireCustody(port.0, view, approve, on_saved)
}

#[allow(non_snake_case)]
fn RetireCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
) -> Element {
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RetireRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => {
                    if approve {
                        p.approve_retirement(&submit_id, &request).await.map(Some)
                    } else {
                        p.request_retirement(&submit_id, &request).await.map(Some)
                    }
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let pending = view.asset.state == "retirement_pending";
    let title = if approve {
        "Approve retirement"
    } else if pending {
        "Review updated retirement request"
    } else {
        "Request retirement"
    };
    let intro = if approve {
        "Approving retirement retires this asset and clears its placement and custodian. For assets with cost, Finance disposal must already be posted. Your permission is checked again when it is recorded."
    } else if pending {
        "Review the current asset before renewing. Enter the current reason and evidence. A different authorized reviewer must approve the renewed request."
    } else {
        "Requesting retirement starts review of this asset. The custodian stays named until a reviewer approves. Your permission is checked again when it is recorded."
    };
    let view_for_submit = view.clone();
    let reason_id = if approve {
        "ast-approve-reason"
    } else {
        "ast-retire-reason"
    };
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let blocker = if approve {
        approve_blocker(&view)
    } else {
        retire_blocker(&view)
    };
    if let Some(blocker) = &blocker {
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "{title}",
            h3 { class: "ast-h3", "{title}" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", if approve { "Retirement approved" } else { "Retirement requested" } }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "{intro}" }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_id}",
                    "Reason and evidence"
                    textarea {
                        id: "{reason_id}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match retire_input_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted retirement change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match retire_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(RetireRequest {
                                                expected_version: view_for_submit.version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting {
                        "Recording…"
                    } else if approve {
                        "Approve retirement"
                    } else if pending {
                        "Send updated request"
                    } else {
                        "Send retirement request"
                    }
                }
            }
        }
    }
}

#[component]
fn ConditionCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    ConditionCustody(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn ConditionCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    let initial = if matches!(view.asset.condition.as_str(), "good" | "degraded" | "unsafe") {
        view.asset.condition.clone()
    } else {
        "good".to_owned()
    };
    let mut condition = use_signal(move || initial.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<ConditionRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.record_condition(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let condition_now = condition.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = condition_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Record condition",
                h3 { class: "ast-h3", "Record condition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Record condition",
            h3 { class: "ast-h3", "Record condition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Condition recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Recording condition updates this asset's condition without changing its custodian or placement. Marking an asset unsafe blocks custody assignment until its condition is resolved. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition",
                    "Condition"
                    select {
                        id: "ast-condition",
                        class: "ast-input",
                        value: "{condition_now}",
                        onchange: move |event| condition.set(event.value()),
                        option { value: "good", "Good" }
                        option { value: "degraded", "Degraded" }
                        option { value: "unsafe", "Unsafe" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-condition-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let condition_text = condition.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match condition_input_error(&condition_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.condition != condition_text
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted condition change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match condition_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(ConditionRequest {
                                                expected_version: view_for_submit.version,
                                                condition: condition_text,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record condition" }
                }
            }
        }
    }
}


#[component]
fn LinkCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    LinkCustody(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn LinkCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    let mut finance = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<LinkFinanceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.link_finance(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let finance_now = finance.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        finance.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = link_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Link Finance asset",
                h3 { class: "ast-h3", "Link Finance asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Link Finance asset",
            h3 { class: "ast-h3", "Link Finance asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Finance asset linked" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Linking records a recognized Finance asset against this physical asset. The recorded Finance asset cannot be replaced. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-finance-asset",
                    "Finance asset"
                    select {
                        id: "ast-finance-asset",
                        class: "ast-input",
                        value: "{finance_now}",
                        onchange: move |event| finance.set(event.value()),
                        option { value: "", "Choose a Finance asset" }
                        for option in view.finance_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{finance_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-link-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-link-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let finance_text = finance.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        let candidate = finance_candidate(&view_for_submit, &finance_text);
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match link_input_error(&candidate_id, candidate_version, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.finance_asset_id != candidate_id
                                        || held.finance_asset_version != candidate_version
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted Finance link first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match link_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(LinkFinanceRequest {
                                                expected_version: view_for_submit.version,
                                                finance_asset_id: candidate_id,
                                                finance_asset_version: candidate_version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Link Finance asset" }
                }
            }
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
    let mut picked = use_signal(|| None::<String>);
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
    let (named_rows, unnamed_rows, board_waiting, board_error) =
        match view((*got_assets).as_ref()) {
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
    let want = picked.read().clone();
    let board_asset = match (&want, view((*got_assets).as_ref())) {
        (Some(id), View::Ready(page)) => find_asset(page, id).cloned(),
        _ => None,
    };
    let retry_assets = Callback::new(move |_: ()| {
        let mut r = assets;
        r.restart();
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
                    span { class: "ast-tile-label", "Custody" }
                    span { class: "ast-tile-value", "{cus_value}" }
                    span { class: "ast-tile-caption", "{cus_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Maintenance work" }
                    span { class: "ast-tile-value", "{wrk_value}" }
                    span { class: "ast-tile-caption", "{wrk_caption}" }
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
                    p { class: "ast-muted", "Assets with no custodian named need assignment follow-up. Open one to review its custody detail." }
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
                                onclick: move |_| picked.set(Some(row.id.clone())),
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
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if let Some(asset) = &board_asset {
                        {custody_detail(asset)}
                    }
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
    let mut filter = use_signal(|| Custody::All);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let assign_port = port.clone();
    let got = list.read();
    let want_filter = *filter.read();
    let (rows, list_error, counts) = match view((*got).as_ref()) {
        View::Ready(page) => (
            custody_assets(page, want_filter)
                .iter()
                .map(|asset| asset_row(*asset))
                .collect::<Vec<Row>>(),
            None,
            (page.items.len(), custody_counts(page)),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), (0, (0, 0))),
        View::Wait => (Vec::new(), None, (0, (0, 0))),
    };
    let (total, (named_count, unnamed_count)) = counts;
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let hidden = match (&want, view((*got).as_ref())) {
        (Some(id), View::Ready(page)) => {
            !custody_assets(page, want_filter)
                .iter()
                .any(|asset| &asset.id == id)
        }
        _ => false,
    };
    let shown_id = if hidden { None } else { want.clone() };
    let got_record = record.read();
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
                            onclick: move |_| filter.set(Custody::All),
                            "All · {total}"
                        }
                        button {
                            class: if want_filter == Custody::Named { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Named { "true" } else { "false" },
                            onclick: move |_| filter.set(Custody::Named),
                            "Custodian named · {named_count}"
                        }
                        button {
                            class: if want_filter == Custody::Unnamed { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Unnamed { "true" } else { "false" },
                            onclick: move |_| filter.set(Custody::Unnamed),
                            "No custodian named · {unnamed_count}"
                        }
                    }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets yet" }
                        p { class: "ast-muted", "Registered assets will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets match this custody filter" }
                        p { class: "ast-muted", "Try another custody filter." }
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
            if let Some(id) = &shown_id {
                section { class: "ast-card", aria_label: "Asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "Asset {id}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {asset_detail_view(detail)}
                            AssignCustodyPanel {
                                key: "assign-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            ConditionCustodyPanel {
                                key: "condition-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            LinkCustodyPanel {
                                key: "link-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            RetireCustodyPanel {
                                key: "retire-request-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: false,
                                on_saved: refresh_record,
                            }
                            if detail.asset.state == "retirement_pending" {
                                RetireCustodyPanel {
                                    key: "retire-approve-{detail.asset.id}",
                                    port: AssignPort(assign_port.clone()),
                                    view: detail.clone(),
                                    approve: true,
                                    on_saved: refresh_record,
                                }
                            }
                        },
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
        async move { p.get_asset_detail(&want).await }
    });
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
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Asset record",
                h2 { class: "ast-h2", "Asset {id}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {asset_detail_view(detail)}
                        AssignCustodyPanel {
                            key: "assign-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        ConditionCustodyPanel {
                            key: "condition-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        LinkCustodyPanel {
                            key: "link-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        RetireCustodyPanel {
                            key: "retire-request-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            approve: false,
                            on_saved: refresh_record,
                        }
                        if detail.asset.state == "retirement_pending" {
                            RetireCustodyPanel {
                                key: "retire-approve-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: true,
                                on_saved: refresh_record,
                            }
                        }
                    },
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
        async move { p.get_work(&want).await }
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
