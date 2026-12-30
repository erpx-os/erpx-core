use dioxus::prelude::*;
use crate::port::{ApplicationDetail, Proposal, ProposalAction, ProposalReceipt, Recommendation, RecruitError};
use crate::shared::{candidate_current, conflict_blocked, error_line, fail_block, mint_proposal_key, purchase_ok, recommendation_label, recommendation_of, score_label, score_of};

pub fn review_purchase_ok(detail: &ApplicationDetail, action: ProposalAction) -> bool {
    (action == ProposalAction::Reject || candidate_current(detail))
        && purchase_ok(
            detail,
            "recruit.applications",
            action == ProposalAction::Reject,
        )
}

pub fn proposal_status_label(status: &str) -> String {
    match status {
        "submitted" => "Submitted".to_owned(),
        "accepted" => "Accepted".to_owned(),
        "rejected" => "Rejected".to_owned(),
        other => other.to_owned(),
    }
}

pub fn review_action_label(action: ProposalAction) -> &'static str {
    match action {
        ProposalAction::Accept => "Accept proposal",
        ProposalAction::Reject => "Reject proposal",
    }
}

pub fn proposal_ok(score: &str, evidence: &str) -> bool {
    score_of(score).is_some() && (3..=3000).contains(&evidence.trim().chars().count())
}

pub fn review_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn can_submit_proposal(detail: &ApplicationDetail) -> bool {
    detail.can_write == Some(true)
        && candidate_current(detail)
        && purchase_ok(detail, "recruit.applications", false)
        && detail.application.state == "interview"
        && detail.proposal.is_none()
        && detail.version.is_some_and(|version| version >= 1)
        && matches!(
            (detail.actor_id.as_deref(), detail.owner_id.as_deref()),
            (Some(actor), Some(owner)) if !actor.is_empty() && actor == owner
        )
}

pub fn can_review_proposal(detail: &ApplicationDetail) -> bool {
    let Some(proposal) = &detail.proposal else {
        return false;
    };
    detail.can_write == Some(true)
        && (purchase_ok(detail, "recruit.applications", false)
            || purchase_ok(detail, "recruit.applications", true))
        && detail.can_review == Some(true)
        && proposal.status == "submitted"
        && proposal.version >= 1
        && matches!(
            (detail.actor_id.as_deref(), proposal.submitted_by.as_deref()),
            (Some(actor), Some(submitted)) if !actor.is_empty() && !submitted.is_empty() && actor != submitted
        )
}

pub fn proposal_create_key() -> Option<String> {
    mint_proposal_key("rec-proposal-")
}

pub fn proposal_review_key() -> Option<String> {
    mint_proposal_key("rec-proposal-review-")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalCreateDraft {
    pub application_id: String,
    pub application_version: i64,
    pub recommendation: Recommendation,
    pub score_bps: i64,
    pub evidence: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalReviewDraft {
    pub proposal_id: String,
    pub action: ProposalAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub struct ProposalHandlers {
    pub recommendation: Callback<Recommendation>,
    pub score: Callback<String>,
    pub evidence: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

pub struct ReviewHandlers {
    pub pick: Callback<ProposalAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn proposal_view(
    detail: &ApplicationDetail,
    recommendation: Recommendation,
    score: &str,
    evidence: &str,
    saving: bool,
    saved: Option<&ProposalReceipt>,
    error: Option<&RecruitError>,
    h: ProposalHandlers,
) -> Element {
    if let Some(proposal) = &detail.proposal {
        return rsx! {
            div { class: "rec-actions",
                h3 { class: "rec-h3", "Interview feedback" }
                dl { class: "rec-fields",
                    div { class: "rec-field",
                        dt { "Recommendation" }
                        dd { "{recommendation_label(&proposal.recommendation)}" }
                    }
                    div { class: "rec-field",
                        dt { "Score" }
                        dd { "{score_label(proposal.score_bps)}" }
                    }
                    div { class: "rec-field",
                        dt { "Proposal" }
                        dd { "{proposal_status_label(&proposal.status)}" }
                    }
                    div { class: "rec-field",
                        dt { "Evidence" }
                        dd { "{proposal.evidence}" }
                    }
                }
            }
        };
    }
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    if detail.application.state != "interview" {
        return rsx! {};
    }
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Interview feedback saved" }
                p { class: "rec-muted", "{proposal_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    if !can_submit_proposal(detail) {
        let note = match (detail.actor_id.as_deref(), detail.owner_id.as_deref()) {
            (Some(actor), Some(owner)) if !actor.is_empty() && actor != owner => {
                "Only the application owner can record interview feedback for this candidate."
            }
            _ if !candidate_current(detail) => {
                "Current recruitment consent and retention evidence are required before recording interview feedback for this candidate."
            }
            _ if detail.version.is_none() => {
                "Refresh the application before recording interview feedback."
            }
            _ => "The application owner can record interview feedback here.",
        };
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = proposal_ok(score, evidence);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Interview feedback" }
            div { class: "rec-filters",
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-proposal-recommendation", "Recommendation" }
                    select {
                        id: "rec-proposal-recommendation",
                        class: "rec-input",
                        value: "{recommendation.wire()}",
                        disabled: saving,
                        onchange: move |event| {
                            if let Some(value) = recommendation_of(&event.value()) {
                                h.recommendation.call(value);
                            }
                        },
                        option { value: "hire", "Hire" }
                        option { value: "hold", "Hold" }
                        option { value: "reject", "Reject" }
                    }
                }
                div { class: "rec-filter",
                    label { class: "rec-label", r#for: "rec-proposal-score", "Score (0 to 10000)" }
                    input {
                        id: "rec-proposal-score",
                        class: "rec-input",
                        r#type: "number",
                        min: "0",
                        max: "10000",
                        step: "1",
                        placeholder: "8750",
                        value: "{score}",
                        disabled: saving,
                        oninput: move |event| h.score.call(event.value()),
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-proposal-evidence", "Interview evidence" }
                textarea {
                    id: "rec-proposal-evidence",
                    class: "rec-input rec-area",
                    rows: "3",
                    placeholder: "What did the interview show?",
                    value: "{evidence}",
                    disabled: saving,
                    oninput: move |event| h.evidence.call(event.value()),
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
                        "Submit interview feedback"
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
pub(crate) fn review_view(
    detail: &ApplicationDetail,
    action: Option<ProposalAction>,
    reason: &str,
    saving: bool,
    saved: Option<&ProposalReceipt>,
    error: Option<&RecruitError>,
    h: ReviewHandlers,
) -> Element {
    if detail.can_write != Some(true) {
        return rsx! {};
    }
    let Some(proposal) = &detail.proposal else {
        return rsx! {};
    };
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Proposal review saved" }
                p { class: "rec-muted", "{proposal_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh application"
                }
            }
        };
    }
    if !can_review_proposal(detail) {
        let note = match (detail.actor_id.as_deref(), proposal.submitted_by.as_deref()) {
            (Some(actor), Some(submitted)) if !actor.is_empty() && actor == submitted => {
                "An independent reviewer must review this proposal."
            }
            _ if detail.can_review != Some(true) => {
                "Proposal review needs reviewer access in this workspace."
            }
            _ if proposal.status == "submitted" => {
                "This proposal is waiting for an independent review."
            }
            _ => "",
        };
        if note.is_empty() {
            return rsx! {};
        }
        return rsx! {
            p { class: "rec-muted rec-actions", "{note}" }
        };
    }
    let ready_ok = action.is_some_and(|act| review_purchase_ok(detail, act)) && review_ok(reason);
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Review proposal" }
            if !candidate_current(detail) {
                p { class: "rec-muted", "Accepting this proposal needs current recruitment consent and retention evidence for this candidate." }
            }
            div { class: "rec-stages", role: "group", aria_label: "Proposal review",
                for act in [ProposalAction::Accept, ProposalAction::Reject] {
                    if review_purchase_ok(detail, act) {
                        button {
                            key: "{act.wire()}",
                            class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                            aria_pressed: if Some(act) == action { "true" } else { "false" },
                            disabled: saving,
                            onclick: move |_| h.pick.call(act),
                            span { class: "rec-stage-label", "{review_action_label(act)}" }
                        }
                    }
                }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-review-reason", "Reason" }
                input {
                    id: "rec-review-reason",
                    class: "rec-input",
                    r#type: "text",
                    placeholder: "Why is this proposal being reviewed this way?",
                    value: "{reason}",
                    disabled: saving,
                    oninput: move |event| h.reason.call(event.value()),
                }
            }
            div { class: "rec-change-actions",
                button {
                    class: "rec-btn",
                    disabled: saving || !ready_ok || conflict_blocked(error),
                    onclick: move |_| h.submit.call(()),
                    if saving {
                        "Saving…"
                    } else if let Some(act) = action.filter(|act| review_purchase_ok(detail, *act)) {
                        "{review_action_label(act)}"
                    } else {
                        "Review proposal"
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
