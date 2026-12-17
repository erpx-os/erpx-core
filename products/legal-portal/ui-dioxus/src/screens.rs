use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::escape;

use crate::port::{LegalPortalError, LegalPortalPort, Share, ShareDetail, Snapshot};

const CSS: &str = include_str!("legal-portal.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRow {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub href: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a LegalPortalError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LegalPortalError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &LegalPortalError) -> String {
    match error {
        LegalPortalError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LegalPortalError::Forbidden(message) => message.clone(),
        LegalPortalError::NotFound => "That shared document was not found.".to_owned(),
        LegalPortalError::Conflict(message) => message.clone(),
        LegalPortalError::Unavailable(message) => message.clone(),
        LegalPortalError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &LegalPortalError) -> bool {
    matches!(
        error,
        LegalPortalError::Unauthorized | LegalPortalError::Unavailable(_)
    )
}

pub fn share_row(share: &Share) -> ShareRow {
    ShareRow {
        id: share.id.clone(),
        title: share.name.clone(),
        sub: format!("v{}", share.version),
        expires_at: share.expires_at,
    }
}

pub fn share_rows(shares: &[Share]) -> Vec<ShareRow> {
    shares.iter().map(share_row).collect()
}

pub fn quick_items(slug: &str, shares: &[Share]) -> Vec<QuickItem> {
    shares
        .iter()
        .map(|share| QuickItem {
            id: format!("share:{}", share.id),
            title: if share.name.is_empty() {
                "Shared document".to_owned()
            } else {
                share.name.clone()
            },
            description: format!("Version {}", share.version),
            href: format!("/legal-portal/{}?share={}", escape(slug), escape(&share.id)),
        })
        .collect()
}

pub fn detail_matches(detail: &ShareDetail, id: &str) -> bool {
    detail.share_id == id
}

fn picked_is(want: &Option<String>, id: &str) -> bool {
    want.as_deref() == Some(id)
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "lp-head",
            p { class: "lp-eyebrow", "Legal portal · {slug}" }
            h1 { class: "lp-title", "{title}" }
        }
    }
}

fn fail_block(error: &LegalPortalError, retry: Callback<()>) -> Element {
    if *error == LegalPortalError::Unauthorized {
        rsx! {
            div { class: "lp-card", role: "alert",
                p { class: "lp-empty-title", "Sign-in required" }
                p { class: "lp-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "lp-btn lp-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "lp-card", role: "alert",
                p { class: "lp-error", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "lp-btn lp-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn detail_block(detail: &ShareDetail) -> Element {
    rsx! {
        div { class: "lp-card",
            h2 { "{detail.doc.name} · v{detail.doc.version}" }
            p { class: "lp-meta", "SHA-256: {detail.doc.checksum}" }
            p { class: "lp-meta", "Kind: {detail.kind}" }
            pre { class: "lp-pre", "{detail.doc.body}" }
            if !detail.comments.is_empty() {
                h3 { "Shared discussion" }
                for comment in &detail.comments {
                    p { class: "lp-pre", "{comment.body}" }
                }
            }
            if detail.kind == "counsel" && !detail.billing.is_empty() {
                h3 { "Submitted time or fees" }
                for row in &detail.billing {
                    p { "{row.title} · {row.state} · {row.minutes} minutes · {row.amount} minor units" }
                }
            }
            for envelope in &detail.envelopes {
                div { class: "lp-card",
                    h3 { "Signature · {envelope.state}" }
                    p { class: "lp-pre", "{envelope.consent}" }
                }
            }
        }
    }
}

fn not_found() -> Element {
    rsx! {
        div { class: "lp-empty", role: "status",
            p { class: "lp-empty-title", "Shared document not found" }
            p { class: "lp-muted", "It may belong to another account, or it may no longer be available." }
        }
    }
}

#[allow(non_snake_case)]
pub fn ShareRecord(port: Arc<dyn LegalPortalPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_share(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "lp-root",
            style { "{CSS}" }
            {head("Shared document", &holding_slug)}
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "lp-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(Some(detail)) if detail_matches(detail, &id) => detail_block(detail),
                View::Ready(Some(_)) => rsx! {
                    p { class: "lp-error", role: "alert", "The shared-document source changed." }
                },
                View::Ready(None) => not_found(),
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalHome(port: Arc<dyn LegalPortalPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let home = use_resource(move || {
        let p = first.clone();
        async move { p.snapshot(None).await }
    });
    let picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.get_share(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = home.read();
    let retry_home = Callback::new(move |_: ()| {
        let mut h = home;
        h.restart();
    });
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let slug_now = holding_slug.clone();
    rsx! {
        div { class: "lp-root",
            style { "{CSS}" }
            {head("Legal portal", &holding_slug)}
            p { class: "lp-muted", "Only document versions explicitly shared with your account appear here." }
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "lp-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry_home),
                View::Ready(snapshot) => rsx! {
                    {home_block(snapshot, &slug_now, want.clone(), picked)}
                    match (&want, (*got_record).as_ref()) {
                        (Some(id), Some(Ok(Some(detail))))
                            if picked_is(&want, id) && detail_matches(detail, id) =>
                        {
                            detail_block(detail)
                        }
                        (Some(_), Some(Ok(Some(_)))) => rsx! {
                            p { class: "lp-error", role: "alert", "The shared-document source changed." }
                        },
                        (Some(_), Some(Ok(None))) => not_found(),
                        (Some(_), Some(Err(error))) => fail_block(error, retry_record),
                        (Some(_), None) => rsx! { p { class: "lp-muted", "Opening shared document…" } },
                        (None, _) => rsx! {},
                    }
                },
            }
        }
    }
}

fn home_block(
    snapshot: &Snapshot,
    slug: &str,
    _want: Option<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let rows = share_rows(&snapshot.shares);
    let items = quick_items(slug, &snapshot.shares);
    rsx! {
        section { class: "lp-card", aria_label: "Shared documents",
            if rows.is_empty() {
                p { class: "lp-muted", "No documents have been shared with this verified account." }
            }
            div { class: "lp-list",
                for row in rows {
                    button {
                        class: "lp-btn lp-row",
                        onclick: move |_| {
                            let id = row.id.clone();
                            picked.set(Some(id));
                        },
                        span { "{row.title} · {row.sub}" }
                        span { class: "lp-meta", "Access expires {row.expires_at}" }
                    }
                }
            }
            if !items.is_empty() {
                div { class: "lp-list", aria_label: "Quick access",
                    for item in items {
                        a { href: "{item.href}", "{item.title} · {item.description}" }
                    }
                }
            }
        }
    }
}
