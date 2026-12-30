use dioxus::prelude::*;
use crate::port::{ApplicationDetail, Candidate, Offer, OfferAction, OfferReceipt, RecruitError};
use crate::shared::{amount_label, amount_minor_of, conflict_blocked, currency_of, date_ok, error_line, fail_block, mint_proposal_key, purchase_ok};

pub fn offer_saved_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferCreateDraft>,
    receipt: &OfferReceipt,
) -> Option<OfferReceipt> {
    let detail = detail?;
    let draft = draft?;
    (draft.application_id == detail.application.id
        && receipt.id == format!("talent-offer-{}", draft.key))
        .then(|| receipt.clone())
}

pub fn offer_error_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferCreateDraft>,
    error: &RecruitError,
) -> Option<RecruitError> {
    let detail = detail?;
    let draft = draft?;
    (draft.application_id == detail.application.id).then(|| error.clone())
}

pub fn offer_change_saved_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferChangeDraft>,
    receipt: &OfferReceipt,
) -> Option<OfferReceipt> {
    let detail = detail?;
    let draft = draft?;
    let current = detail
        .offer
        .as_ref()
        .is_some_and(|offer| draft.offer_id == offer.id);
    (current && receipt.id == draft.offer_id).then(|| receipt.clone())
}

pub fn offer_change_error_for(
    detail: Option<&ApplicationDetail>,
    draft: Option<&OfferChangeDraft>,
    error: &RecruitError,
) -> Option<RecruitError> {
    let detail = detail?;
    let draft = draft?;
    let current = detail
        .offer
        .as_ref()
        .is_some_and(|offer| draft.offer_id == offer.id);
    current.then(|| error.clone())
}

pub fn offer_create_key() -> Option<String> {
    mint_proposal_key("rec-offer-")
}

pub fn offer_change_key() -> Option<String> {
    mint_proposal_key("rec-offer-change-")
}

pub fn offer_draft_ok(
    currency: &str,
    amount: &str,
    start: &str,
    expires: &str,
    terms: &str,
) -> bool {
    currency_of(currency).is_some()
        && amount_minor_of(amount).is_some()
        && date_ok(start)
        && date_ok(expires)
        && start.trim() <= expires.trim()
        && (3..=3000).contains(&terms.trim().chars().count())
}

pub fn offer_change_ok(action: OfferAction, reason: &str, evidence: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
        && (action != OfferAction::Accept || (3..=3000).contains(&evidence.trim().chars().count()))
}

pub fn offer_status_label(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "approved" => "Approved".to_owned(),
        "sent" => "Sent".to_owned(),
        "accepted" => "Accepted".to_owned(),
        "declined" => "Declined".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        other => other.to_owned(),
    }
}

pub fn offer_action_label(action: OfferAction) -> &'static str {
    match action {
        OfferAction::Approve => "Approve offer",
        OfferAction::Send => "Send offer",
        OfferAction::Accept => "Accept offer",
        OfferAction::Decline => "Decline offer",
        OfferAction::Withdraw => "Withdraw offer",
    }
}

pub fn can_draft_offer(detail: &ApplicationDetail) -> bool {
    detail.can_write == Some(true)
        && purchase_ok(detail, "recruit.offers", false)
        && detail.application.state == "selected"
        && detail.offer.is_none()
        && detail.version.is_some_and(|version| version >= 1)
        && detail.proposal_status.as_deref() == Some("accepted")
}

pub fn legal_offer_actions(detail: &ApplicationDetail) -> Vec<OfferAction> {
    if detail.can_write != Some(true) {
        return Vec::new();
    }
    let Some(offer) = &detail.offer else {
        return Vec::new();
    };
    let independent = detail.can_review == Some(true)
        && matches!(
            (detail.actor_id.as_deref(), offer.created_by.as_deref()),
            (Some(actor), Some(created))
                if !actor.is_empty() && !created.is_empty() && actor != created
        );
    let actions = match offer.status.as_str() {
        "draft" => {
            let mut actions = Vec::new();
            if independent {
                actions.push(OfferAction::Approve);
            }
            actions.push(OfferAction::Withdraw);
            actions
        }
        "approved" => vec![OfferAction::Send, OfferAction::Withdraw],
        "sent" => vec![
            OfferAction::Accept,
            OfferAction::Decline,
            OfferAction::Withdraw,
        ],
        _ => Vec::new(),
    };
    actions
        .into_iter()
        .filter(|act| {
            purchase_ok(
                detail,
                "recruit.offers",
                matches!(
                    act,
                    OfferAction::Accept | OfferAction::Decline | OfferAction::Withdraw
                ),
            )
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferCreateDraft {
    pub application_id: String,
    pub application_version: i64,
    pub currency: String,
    pub base_amount: String,
    pub start_date: String,
    pub expires_on: String,
    pub terms: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferChangeDraft {
    pub offer_id: String,
    pub action: OfferAction,
    pub expected_version: i64,
    pub reason: String,
    pub acceptance_evidence: Option<String>,
    pub key: String,
}

pub struct OfferHandlers {
    pub currency: Callback<String>,
    pub amount: Callback<String>,
    pub start: Callback<String>,
    pub expires: Callback<String>,
    pub terms: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

pub struct OfferChangeHandlers {
    pub pick: Callback<OfferAction>,
    pub reason: Callback<String>,
    pub evidence: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn offer_view(
    detail: &ApplicationDetail,
    currency: &str,
    amount: &str,
    start: &str,
    expires: &str,
    terms: &str,
    saving: bool,
    saved: Option<&OfferReceipt>,
    error: Option<&RecruitError>,
    h: OfferHandlers,
) -> Element {
    if let Some(offer) = &detail.offer {
        return rsx! {
            div { class: "rec-actions",
                h3 { class: "rec-h3", "Offer" }
                dl { class: "rec-fields",
                    div { class: "rec-field",
                        dt { "Offer status" }
                        dd { "{offer_status_label(&offer.status)}" }
                    }
                    div { class: "rec-field",
                        dt { "Monthly compensation" }
                        dd { "{amount_label(offer.base_amount_minor, &offer.currency)}" }
                    }
                    div { class: "rec-field",
                        dt { "Start date" }
                        dd { "{offer.start_date}" }
                    }
                    div { class: "rec-field",
                        dt { "Expiry date" }
                        dd { "{offer.expires_on}" }
                    }
                    div { class: "rec-field",
                        dt { "Terms" }
                        dd { "{offer.terms}" }
                    }
                    if let Some(evidence) = &offer.accepted_evidence {
                        div { class: "rec-field",
                            dt { "Acceptance evidence" }
                            dd { "{evidence}" }
                        }
                    }
                }
            }
        };
    }
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    if detail.application.state != "selected" {
        return rsx! {};
    }
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Offer drafted" }
                p { class: "rec-muted", "{offer_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    if !can_draft_offer(detail) {
        let note = match detail.proposal_status.as_deref() {
            Some("accepted") => "Refresh the application before drafting an offer.",
            _ => "Drafting an offer needs an accepted proposal for this selected candidate.",
        };
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = offer_draft_ok(currency, amount, start, expires, terms);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Draft offer" }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-currency", "Currency" }
                    input {
                        id: "rec-offer-currency",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "THB",
                        value: "{currency}",
                        disabled: saving,
                        oninput: move |event| h.currency.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-amount", "Monthly amount" }
                    input {
                        id: "rec-offer-amount",
                        class: "rec-input",
                        r#type: "text",
                        placeholder: "45000.50",
                        value: "{amount}",
                        disabled: saving,
                        oninput: move |event| h.amount.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-start", "Start date" }
                    input {
                        id: "rec-offer-start",
                        class: "rec-input",
                        r#type: "date",
                        value: "{start}",
                        disabled: saving,
                        oninput: move |event| h.start.call(event.value()),
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-expires", "Expiry date" }
                    input {
                        id: "rec-offer-expires",
                        class: "rec-input",
                        r#type: "date",
                        value: "{expires}",
                        disabled: saving,
                        oninput: move |event| h.expires.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-offer-terms", "Terms" }
                textarea {
                    id: "rec-offer-terms",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "Terms of this offer",
                    value: "{terms}",
                    disabled: saving,
                    oninput: move |event| h.terms.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else {
                        "Draft offer"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn offer_change_view(
    detail: &ApplicationDetail,
    action: Option<OfferAction>,
    reason: &str,
    evidence: &str,
    saving: bool,
    saved: Option<&OfferReceipt>,
    error: Option<&RecruitError>,
    h: OfferChangeHandlers,
) -> Element {
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    let Some(offer) = &detail.offer else {
        return rsx! {};
    };
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Offer saved" }
                p { class: "rec-muted", "{offer_status_label(&receipt.status)} · Version {receipt.version}" }
                if let Some(handoff) = &receipt.handoff_id {
                    p { class: "rec-muted", "Hire handoff {handoff}" }
                }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    let actions = legal_offer_actions(detail);
    if actions.is_empty() {
        let note = match (
            offer.status.as_str(),
            detail.actor_id.as_deref(),
            offer.created_by.as_deref(),
        ) {
            ("draft", Some(actor), Some(created)) if !actor.is_empty() && actor == created => {
                "An independent reviewer must approve this offer."
            }
            ("draft", ..) if detail.can_review != Some(true) => {
                "Offer approval needs reviewer access in this workspace."
            }
            ("draft", ..) => "This offer is waiting for an independent review.",
            _ => "",
        };
        if note.is_empty() {
            return rsx! {};
        }
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = action.is_some_and(|act| offer_change_ok(act, reason, evidence));
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Change offer" }
            div { class: "rec-stages", role: "group", aria_label: "Offer change",
                for act in actions.clone() {
                    button {
                        key: "{act.wire()}",
                        class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                        aria_pressed: if Some(act) == action { "true" } else { "false" },
                        disabled: saving,
                        onclick: move |_| h.pick.call(act),
                        span { class: "rec-stage-label", "{offer_action_label(act)}" }
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-offer-change-reason", "Reason" }
                input {
                    id: "rec-offer-change-reason",
                    class: "rec-input",
                    r#type: "text",
                    placeholder: "Why is this offer changing?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            if action == Some(OfferAction::Accept) {
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-offer-evidence", "Candidate acceptance evidence" }
                    textarea {
                        id: "rec-offer-evidence",
                        class: "rec-input rec-area",
                        rows: "3",
                        placeholder: "How did the candidate accept?",
                        value: "{evidence}",
                        disabled: saving,
                        oninput: move |event| h.evidence.call(event.value()),
                    }
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action {
                        "{offer_action_label(act)}"
                    } else {
                        "Change offer"
                    }
                }
                if saving {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
            }
        }
        if let Some(error) = error {
            if matches!(error, RecruitError::Conflict(_)) {
                div { class: "rec-load-error",
                    p { class: "rec-error", role: "alert", "{error_line(error)}" }
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.refresh.call(()),
                        "Refresh application"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}
