use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Candidate, CandidatePrivacy, PrivacyAction, PrivacyEvent, PrivacyReceipt, RecruitError, RecruitPort};
use crate::shared::{CSS, RecPort, View, conflict_blocked, error_line, fail_block, flight_stamp, head, held_locked, held_uncertain, held_without_error, hide_pending, mint_proposal_key, not_found, privacy_status_label, scope_key, stamp_guard, view};

pub fn candidate_privacy_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<CandidatePrivacy>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<CandidatePrivacy>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|privacy| want != Some(privacy.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn privacy_action_of(wire: &str) -> Option<PrivacyAction> {
    match wire {
        "hold" => Some(PrivacyAction::Hold),
        "release" => Some(PrivacyAction::Release),
        "withdraw" => Some(PrivacyAction::Withdraw),
        "erase" => Some(PrivacyAction::Erase),
        _ => None,
    }
}

pub fn privacy_action_label(action: PrivacyAction) -> &'static str {
    match action {
        PrivacyAction::Hold => "Preserve candidate contact",
        PrivacyAction::Release => "Release candidate preservation hold",
        PrivacyAction::Withdraw => "Withdraw recruitment processing",
        PrivacyAction::Erase => "Independently erase withdrawn contact",
    }
}

pub fn privacy_action_note(action: PrivacyAction) -> &'static str {
    match action {
        PrivacyAction::Erase => {
            "This independently approved action erases recruitment contact fields after withdrawal and release of preservation holds. Original decisions, source identifiers and audit evidence remain."
        }
        PrivacyAction::Withdraw => {
            "Withdraw recruitment processing while preserving existing source decisions and Legal holds."
        }
        PrivacyAction::Hold => {
            "Preserve the existing contact record for an authorized obligation. The hold does not authorize new recruitment processing."
        }
        PrivacyAction::Release => {
            "Release the existing preservation hold after reviewing the obligation. Recruitment consent and withdrawal state remain separate."
        }
    }
}

pub fn legal_privacy_actions(view: &CandidatePrivacy) -> Vec<PrivacyAction> {
    let granted = |action: PrivacyAction| match action {
        PrivacyAction::Hold => view.can_hold == Some(true),
        PrivacyAction::Release => view.can_release == Some(true),
        PrivacyAction::Withdraw => view.can_withdraw == Some(true),
        PrivacyAction::Erase => view.can_erase == Some(true),
    };
    let purchased = |action: PrivacyAction| match &view.purchase {
        None => true,
        Some(purchase) => {
            if action == PrivacyAction::Withdraw {
                purchase.settle_existing
            } else {
                purchase.history
            }
        }
    };
    let state_ok = |action: PrivacyAction| match action {
        PrivacyAction::Hold => !view.privacy_hold && view.status != "erased",
        PrivacyAction::Release => view.privacy_hold && view.status != "erased",
        PrivacyAction::Withdraw => view.status == "active",
        PrivacyAction::Erase => view.status == "withdrawn" && !view.privacy_hold,
    };
    [
        PrivacyAction::Hold,
        PrivacyAction::Release,
        PrivacyAction::Withdraw,
        PrivacyAction::Erase,
    ]
    .into_iter()
    .filter(|action| granted(*action) && purchased(*action) && state_ok(*action))
    .collect()
}

pub fn candidate_privacy_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn privacy_ok(reason: &str) -> bool {
    (8..=2000).contains(&reason.trim().chars().count())
}

fn civil_from_days(days_in: i64) -> (i64, i64, i64) {
    let shifted = days_in + 719_468;
    let era = shifted.div_euclid(146_097);
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn privacy_time_label(ms: i64) -> String {
    if ms < 0 {
        return ms.to_string();
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    if !(1970..=9999).contains(&year) {
        return ms.to_string();
    }
    let hour = rest / 3_600_000;
    let minute = (rest % 3_600_000) / 60_000;
    let second = (rest % 60_000) / 1_000;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z",
        rest % 1_000
    )
}

pub fn privacy_event_line(event: &PrivacyEvent) -> String {
    let label = match privacy_action_of(&event.action) {
        Some(action) => privacy_action_label(action).to_owned(),
        None if event.action.is_empty() => "Privacy decision".to_owned(),
        None => event.action.clone(),
    };
    format!(
        "Revision {} · {} · {}",
        event.candidate_version,
        label,
        privacy_time_label(event.created_at)
    )
}

pub fn privacy_change_key() -> Option<String> {
    mint_proposal_key("rec-privacy-change-")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyChangeDraft {
    pub id: String,
    pub action: PrivacyAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub struct PrivacyChangeHandlers {
    pub pick: Callback<PrivacyAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub retry: Callback<()>,
    pub refresh: Callback<()>,
}

fn candidate_privacy_detail(view: &CandidatePrivacy) -> Element {
    rsx! {
        if view.status == "erased" {
            p { class: "rec-blocker", role: "alert",
                "This candidate contact has been erased. Original decisions and audit evidence remain."
            }
        }
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Candidate" } dd { "{view.id}" } }
            div { class: "rec-field", dt { "Status" } dd { "{privacy_status_label(&view.status)}" } }
            div { class: "rec-field", dt { "Version" } dd { "{view.version}" } }
            div { class: "rec-field", dt { "Retained until" } dd { "{view.retention_until}" } }
            div { class: "rec-field",
                dt { "Preservation hold" }
                dd { if view.privacy_hold { "Active" } else { "Released" } }
            }
        }
        section { class: "rec-actions", aria_label: "Privacy decisions",
            h3 { class: "rec-h3", "Privacy decisions" }
            if view.history.is_empty() {
                p { class: "rec-muted", "No privacy decisions have been recorded." }
            } else {
                for event in view.history.clone() {
                    p { class: "rec-muted", "{privacy_event_line(&event)}" }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn privacy_change_view(
    view: &CandidatePrivacy,
    action: Option<PrivacyAction>,
    reason: &str,
    saving: bool,
    uncertain: bool,
    saved: Option<&PrivacyReceipt>,
    error: Option<&RecruitError>,
    h: PrivacyChangeHandlers,
) -> Element {
    if let Some(receipt) = saved {
        return rsx! {
            div { class: "rec-done rec-actions", role: "status",
                p { class: "rec-done-title", "Privacy decision saved" }
                p { class: "rec-muted", "{privacy_status_label(&receipt.status)} · Version {receipt.version}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| h.refresh.call(()),
                    "Refresh candidate"
                }
            }
        };
    }
    let actions = legal_privacy_actions(view);
    if actions.is_empty() {
        let note = if view.status == "erased" {
            "This candidate contact has been erased, so no further privacy decision is available."
        } else {
            "No privacy decisions are available for your current role and package."
        };
        return rsx! {
            div { class: "rec-actions",
                h3 { class: "rec-h3", "Privacy decision" }
                p { class: "rec-muted", "{note}" }
            }
        };
    }
    let ready_ok = action.is_some_and(|act| {
        actions.contains(&act) && privacy_ok(reason)
    });
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "Privacy decision" }
            div { class: "rec-stages", role: "group", aria_label: "Privacy decision",
                for act in actions.clone() {
                    button {
                        key: "{act.wire()}",
                        class: if Some(act) == action { "rec-stage rec-stage-active" } else { "rec-stage" },
                        aria_pressed: if Some(act) == action { "true" } else { "false" },
                        disabled: saving,
                        onclick: move |_| h.pick.call(act),
                        span { class: "rec-stage-label", "{privacy_action_label(act)}" }
                    }
                }
            }
            if let Some(act) = action {
                p { class: "rec-muted", "{privacy_action_note(act)}" }
            }
            div { class: "rec-filter",
                label { class: "rec-label", r#for: "rec-privacy-reason", "Privacy decision reason" }
                textarea {
                    id: "rec-privacy-reason",
                    class: "rec-input rec-area",
                    placeholder: "Why is this privacy decision being made?",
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
                    } else if let Some(act) = action {
                        "{privacy_action_label(act)}"
                    } else {
                        "Privacy decision"
                    }
                }
                if saving && !uncertain {
                    span { class: "rec-muted", role: "status", "Saving…" }
                }
                if uncertain {
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| h.retry.call(()),
                        "Retry submitted privacy action"
                    }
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
                        "Refresh candidate"
                    }
                }
            } else {
                {fail_block(error, h.retry)}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecord(port: Arc<dyn RecruitPort>, holding_slug: String, candidate_id: String) -> Element {
    let scope = format!("{}\u{1f}{candidate_id}", scope_key(&holding_slug, &port));
    rsx! {
        CandidatePrivacyRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, candidate_id: candidate_id }
    }
}

#[component]
fn CandidatePrivacyRecordBodyView(port: RecPort, holding_slug: String, candidate_id: String) -> Element {
    candidate_privacy_record_body(port.0, holding_slug, candidate_id)
}

#[allow(non_snake_case)]
fn candidate_privacy_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, candidate_id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| candidate_id.clone());
    if want_pick.read().as_str() != candidate_id.as_str() {
        want_pick.set(candidate_id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_candidate_privacy(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut action_pick = use_signal(|| None::<PrivacyAction>);
    let mut reason_pick = use_signal(String::new);
    let mut draft = use_signal(|| None::<PrivacyChangeDraft>);
    let change_port = port.clone();
    let change = use_resource(move || {
        let p = change_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = draft.read().clone();
            let outcome = match current {
                Some(want) => p
                    .change_candidate_privacy(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want_now = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let view_now = match candidate_privacy_view(
        record_pending,
        (*got).as_ref(),
        Some(want_now.as_str()),
    ) {
        View::Ready(Some(privacy)) => Some(privacy.clone()),
        _ => None,
    };
    let draft_now = draft.read().clone();
    let change_pending = *change.state().read() == UseResourceState::Pending;
    let got_change = change.read();
    let saved = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Ready(Some(receipt)) => draft_now
                .as_ref()
                .filter(|draft| receipt.id == draft.id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let change_error = hide_pending(
        change_pending,
        match view((*got_change).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let saving = held_locked(
        draft_now.is_some(),
        change_pending,
        change_error.as_ref(),
    );
    let uncertain_now = held_uncertain(draft_now.is_some(), change_error.as_ref());
    let actions_now = view_now
        .as_ref()
        .map(legal_privacy_actions)
        .unwrap_or_default();
    let action_now = action_pick
        .read()
        .clone()
        .filter(|act| actions_now.contains(act))
        .or_else(|| actions_now.first().copied());
    let reason_now = reason_pick.read().clone();
    let retry_change = Callback::new(move |_: ()| {
        let mut r = change;
        r.restart();
    });
    let refresh_change = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut c = change;
        c.restart();
        draft.set(None);
        action_pick.set(None);
        reason_pick.set(String::new());
    });
    let submit_change = {
        let view_for_submit = view_now.clone();
        let error_for_submit = change_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            let (Some(privacy), Some(act)) = (&view_for_submit, action_now) else {
                return;
            };
            if !legal_privacy_actions(privacy).contains(&act) {
                return;
            }
            let reason = reason_pick.read().trim().to_owned();
            if !privacy_ok(&reason) {
                return;
            }
            let key = match draft.read().clone() {
                Some(current)
                    if current.id == privacy.id
                        && current.action == act
                        && current.expected_version == privacy.version
                        && current.reason == reason =>
                {
                    current.key.clone()
                }
                _ => match privacy_change_key() {
                    Some(key) => key,
                    None => return,
                },
            };
            draft.set(Some(PrivacyChangeDraft {
                id: privacy.id.clone(),
                action: act,
                expected_version: privacy.version,
                reason,
                key,
            }));
        })
    };
    let change_handlers = PrivacyChangeHandlers {
        pick: Callback::new(move |act: PrivacyAction| action_pick.set(Some(act))),
        reason: Callback::new(move |value: String| reason_pick.set(value)),
        submit: submit_change,
        retry: retry_change,
        refresh: refresh_change,
    };
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Candidate privacy", &holding_slug)}
            section { class: "rec-card", aria_label: "Candidate privacy",
                match candidate_privacy_view(record_pending, (*got).as_ref(), Some(want_now.as_str())) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(privacy)) => rsx! {
                        {candidate_privacy_detail(privacy)}
                        {privacy_change_view(privacy, action_now, &reason_now, saving, uncertain_now, saved.as_ref(), change_error.as_ref(), change_handlers)}
                    },
                    View::Ready(None) => not_found("Candidate not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    candidate_id: String,
    section: String,
) -> Element {
    if candidate_privacy_record_section_ok(&section) {
        rsx! {
            { CandidatePrivacyRecord(port, holding_slug, candidate_id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Candidate privacy", &holding_slug)}
                section { class: "rec-card", aria_label: "Candidate privacy",
                    {not_found("Candidate not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecordPane(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    candidate_id: String,
) -> Element {
    rsx! {
        { CandidatePrivacyRecord(port, holding_slug, candidate_id) }
    }
}

#[allow(non_snake_case)]
pub fn CandidatePrivacyRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    candidate_id: String,
    section: String,
) -> Element {
    if candidate_privacy_record_section_ok(&section) {
        rsx! {
            { CandidatePrivacyRecordPane(port, holding_slug, candidate_id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Candidate privacy", &holding_slug)}
                section { class: "rec-card", aria_label: "Candidate privacy",
                    {not_found("Candidate not found")}
                }
            }
        }
    }
}
