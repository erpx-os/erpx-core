use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::feature_engagement::{engagement_entry_visible, engagement_shell_route};
use crate::port::{
    CaptureCandidate, CandidateRow, EngagementError, HandoffCandidate, HandoffReceipt,
    MarketingCandidateHandoffPort, MarketingLeadCandidatePort, build_capture_candidate,
    build_handoff_candidate as build_port_handoff_candidate, independent_creator,
};
use crate::screens::{CSS, engagement_cleared};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateAccess {
    pub company_id: String,
    pub can_read: bool,
    pub can_write: bool,
}

impl CandidateAccess {
    pub fn visible(&self) -> bool {
        candidate_visible(&self.company_id, self.can_read)
    }
}

pub fn candidate_visible(company_id: &str, can_read: bool) -> bool {
    engagement_entry_visible(company_id, can_read)
}

pub fn capture_ready(can_write: bool) -> bool {
    can_write
}

pub fn candidate_href(holding_slug: &str, candidate_id: &str) -> Option<String> {
    engagement_shell_route(holding_slug, candidate_id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateHandoff {
    Open(String),
    Done(String),
    Blocked,
}

pub fn candidate_handoff(row: &CandidateRow) -> CandidateHandoff {
    let lead = row.crm_lead_id.as_deref().map(str::trim).unwrap_or("");
    match row.status.as_str() {
        "pending" if row.version >= 1 && lead.is_empty() => {
            CandidateHandoff::Open(row.id.clone())
        }
        "handed_off" if !lead.is_empty() => CandidateHandoff::Done(lead.to_owned()),
        _ => CandidateHandoff::Blocked,
    }
}

pub fn handoff_line(row: &CandidateRow) -> String {
    match candidate_handoff(row) {
        CandidateHandoff::Open(_) => "Pending CRM handoff.".to_owned(),
        CandidateHandoff::Done(lead) => format!("Handed off as CRM lead {lead}."),
        CandidateHandoff::Blocked => "Candidate is not available for CRM handoff.".to_owned(),
    }
}

pub fn handoff_href(holding_slug: &str, row: &CandidateRow) -> Option<String> {
    match candidate_handoff(row) {
        CandidateHandoff::Open(id) => candidate_href(holding_slug, &id),
        _ => None,
    }
}

pub fn handoff_ready(
    access: &CandidateAccess,
    can_handoff: bool,
    actor_id: Option<&str>,
    row: &CandidateRow,
) -> bool {
    access.visible()
        && access.can_write
        && can_handoff
        && independent_creator(actor_id, &row.created_by)
        && matches!(candidate_handoff(row), CandidateHandoff::Open(_))
}

pub fn build_handoff_candidate(
    row: &CandidateRow,
    consent_confirmed: bool,
    reason: &str,
    due_date: &str,
) -> Result<HandoffCandidate, String> {
    if !matches!(candidate_handoff(row), CandidateHandoff::Open(_)) {
        return Err("Candidate is not available for CRM handoff.".to_owned());
    }
    if !consent_confirmed || row.consent_evidence.trim().chars().count() < 3 {
        return Err("Confirm the recorded consent before handing off to CRM.".to_owned());
    }
    let due = due_date.trim();
    build_port_handoff_candidate(
        row.version,
        reason,
        if due.is_empty() { None } else { Some(due) },
    )
    .map_err(|error| error.to_string())
}

fn same_handoff(left: &HandoffCandidate, right: &HandoffCandidate) -> bool {
    left.expected_version == right.expected_version
        && left.reason == right.reason
        && left.due_date == right.due_date
}

fn handoff_verified(
    candidate_id: &str,
    built: &HandoffCandidate,
    receipt: &HandoffReceipt,
) -> Option<String> {
    let lead = receipt.crm_lead_id.trim();
    if receipt.id != candidate_id
        || receipt.status != "handed_off"
        || receipt.version != built.expected_version + 1
        || lead.is_empty()
    {
        return None;
    }
    Some(lead.to_owned())
}

pub fn candidate_first_touch_line(candidate: &CandidateRow) -> String {
    let campaign = candidate.attribution.get("campaignId").map(String::as_str);
    let source = candidate.attribution.get("source").map(String::as_str);
    match (campaign, source) {
        (Some(campaign), Some(source)) => {
            format!("First touch: campaign {campaign} · source {source}")
        }
        (Some(campaign), None) => format!("First touch: campaign {campaign}"),
        (None, Some(source)) => format!("First touch: source {source}"),
        (None, None) => match candidate.attribution.first_key_value() {
            Some((key, value)) => format!("First touch: {key}={value}"),
            None => "No first-touch attribution recorded.".to_owned(),
        },
    }
}

fn attribution_with_campaign(
    key: &str,
    value: &str,
    campaign: &str,
) -> Result<BTreeMap<String, String>, String> {
    let key = key.trim();
    let value = value.trim();
    let campaign = campaign.trim();
    if !campaign.is_empty() && key == "campaignId" && !value.is_empty() && value != campaign {
        return Err(
            "Conflicting campaignId values. Clear one before capturing.".to_owned(),
        );
    }
    let mut attribution = BTreeMap::new();
    if !key.is_empty() || !value.is_empty() {
        attribution.insert(key.to_owned(), value.to_owned());
    }
    if !campaign.is_empty() {
        attribution.insert("campaignId".to_owned(), campaign.to_owned());
    }
    Ok(attribution)
}

fn same_capture(left: &CaptureCandidate, right: &CaptureCandidate) -> bool {
    left.form_id == right.form_id
        && left.form_version == right.form_version
        && left.branch_id == right.branch_id
        && left.contact_name == right.contact_name
        && left.contact_detail == right.contact_detail
        && left.consent_evidence == right.consent_evidence
        && left.attribution == right.attribution
        && left.brief == right.brief
}

fn panel_scope(
    port: &Arc<dyn MarketingLeadCandidatePort>,
    access: &CandidateAccess,
    can_handoff: bool,
    actor_id: Option<&str>,
) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}",
        port.scope_stamp(),
        access.company_id,
        access.can_read,
        access.can_write,
        can_handoff,
        actor_id.map(str::trim).unwrap_or("")
    )
}

fn full_scope(
    port: &Arc<dyn MarketingLeadCandidatePort>,
    handoff_port: &Arc<dyn MarketingCandidateHandoffPort>,
    access: &CandidateAccess,
    can_handoff: bool,
    actor_id: Option<&str>,
) -> String {
    format!(
        "{}|{}",
        panel_scope(port, access, can_handoff, actor_id),
        handoff_port.scope_stamp()
    )
}

#[derive(Clone)]
pub struct LeadCandidatePort(pub Arc<dyn MarketingLeadCandidatePort>);

impl PartialEq for LeadCandidatePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub struct LeadCandidateHandoffPort(pub Arc<dyn MarketingCandidateHandoffPort>);

impl PartialEq for LeadCandidateHandoffPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
pub fn LeadCandidatesPanel(
    port: LeadCandidatePort,
    handoff_port: LeadCandidateHandoffPort,
    access: CandidateAccess,
    can_handoff: bool,
    actor_id: Option<String>,
    holding_slug: String,
) -> Element {
    let port = port.0;
    let handoff_port = handoff_port.0;
    let mut stamp = use_signal(|| 0_i64);
    let mut f_form_id = use_signal(String::new);
    let mut f_form_version = use_signal(String::new);
    let mut f_branch_id = use_signal(String::new);
    let mut f_contact_name = use_signal(String::new);
    let mut f_contact_detail = use_signal(String::new);
    let mut f_consent = use_signal(String::new);
    let mut f_campaign_id = use_signal(String::new);
    let mut f_attr_key = use_signal(String::new);
    let mut f_attr_value = use_signal(String::new);
    let mut f_brief = use_signal(String::new);
    let mut form_error = use_signal(|| None::<String>);
    let mut recording = use_signal(|| false);
    let mut pending_retry = use_signal(|| None::<CaptureCandidate>);
    let mut handoff_target = use_signal(|| None::<String>);
    let mut handoff_consent = use_signal(|| false);
    let mut handoff_reason = use_signal(String::new);
    let mut handoff_due = use_signal(String::new);
    let mut handoff_error = use_signal(|| None::<String>);
    let mut handoff_outcome = use_signal(|| None::<String>);
    let mut handoff_busy = use_signal(|| false);
    let mut pending_handoff = use_signal(|| None::<(String, HandoffCandidate)>);
    let scope_now = full_scope(&port, &handoff_port, &access, can_handoff, actor_id.as_deref());
    let mut scope_sig =
        use_signal(|| full_scope(&port, &handoff_port, &access, can_handoff, actor_id.as_deref()));
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        form_error.set(None);
        pending_retry.set(None);
        handoff_target.set(None);
        handoff_consent.set(false);
        handoff_reason.set(String::new());
        handoff_due.set(String::new());
        handoff_error.set(None);
        handoff_outcome.set(None);
        handoff_busy.set(false);
        pending_handoff.set(None);
    }
    let visible = access.visible();
    let can_capture = visible && capture_ready(access.can_write);
    let first_port = port.clone();
    let first_scope = scope_now.clone();
    let first = use_resource(move || {
        let p = first_port.clone();
        let scope_at = first_scope.clone();
        async move {
            let fetched = scope_at;
            let _ = stamp.read().clone();
            (fetched, p.list_candidates().await)
        }
    });
    let snapshot = first.read();
    let scoped_rows: Option<&Result<Vec<CandidateRow>, EngagementError>> = match (*snapshot).as_ref()
    {
        Some((tag, result)) if *tag == scope_now => Some(result),
        _ => None,
    };
    let waiting = scoped_rows.is_none() && snapshot.is_none();
    let cleared_now = matches!(scoped_rows, Some(Err(error)) if engagement_cleared(error));
    let list_error = match scoped_rows {
        Some(Err(error)) if !engagement_cleared(error) => Some(error.to_string()),
        _ => None,
    };
    let rows: Vec<CandidateRow> = match scoped_rows {
        Some(Ok(rows)) if visible => rows.clone(),
        _ => Vec::new(),
    };
    let retry = move |_: MouseEvent| {
        let mut held = stamp;
        let next = held.read().clone() + 1;
        held.set(next);
    };
    let port_submit = port.clone();
    let scope_submit = scope_now.clone();
    let live_scope_submit = scope_sig;
    let submit = move |_: MouseEvent| {
        if recording.read().clone() {
            return;
        }
        let form_version = f_form_version.read().trim().parse::<i64>().unwrap_or(0);
        let attribution = match attribution_with_campaign(
            &f_attr_key.read(),
            &f_attr_value.read(),
            &f_campaign_id.read(),
        ) {
            Ok(attribution) => attribution,
            Err(error) => {
                let mut held_error = form_error;
                held_error.set(Some(error));
                return;
            }
        };
        let fresh = build_capture_candidate(
            &f_form_id.read().clone(),
            form_version,
            &f_branch_id.read().clone(),
            &f_contact_name.read().clone(),
            &f_contact_detail.read().clone(),
            &f_consent.read().clone(),
            &attribution,
            &f_brief.read().clone(),
        );
        let fresh = match fresh {
            Ok(fresh) => fresh,
            Err(error) => {
                let mut held_error = form_error;
                held_error.set(Some(error.to_string()));
                return;
            }
        };
        let held = pending_retry.read().clone();
        let built = match held {
            Some(held) if same_capture(&held, &fresh) => held,
            _ => fresh,
        };
        let mut busy = recording;
        busy.set(true);
        let mut held_pending = pending_retry;
        held_pending.set(Some(built.clone()));
        let p = port_submit.clone();
        let scope_at = scope_submit.clone();
        let live_scope = live_scope_submit;
        spawn(async move {
            let captured = p.capture_candidate(&built).await;
            if live_scope.peek().clone() != scope_at {
                let mut busy = recording;
                busy.set(false);
                return;
            }
            match captured {
                Ok(_receipt) => {
                    let listed = p.list_candidates().await;
                    if live_scope.peek().clone() != scope_at {
                        let mut busy = recording;
                        busy.set(false);
                        return;
                    }
                    match listed {
                        Ok(_) => {
                        let mut held = f_form_id;
                        held.set(String::new());
                        let mut held = f_form_version;
                        held.set(String::new());
                        let mut held = f_branch_id;
                        held.set(String::new());
                        let mut held = f_contact_name;
                        held.set(String::new());
                        let mut held = f_contact_detail;
                        held.set(String::new());
                        let mut held = f_consent;
                        held.set(String::new());
                        let mut held = f_campaign_id;
                        held.set(String::new());
                        let mut held = f_attr_key;
                        held.set(String::new());
                        let mut held = f_attr_value;
                        held.set(String::new());
                        let mut held = f_brief;
                        held.set(String::new());
                        let mut held_pending = pending_retry;
                        held_pending.set(None);
                        let mut held_error = form_error;
                        held_error.set(None);
                        let mut held_stamp = stamp;
                        let next = held_stamp.read().clone() + 1;
                        held_stamp.set(next);
                    }
                    Err(error) => {
                        let mut held_error = form_error;
                        held_error.set(Some(error.to_string()));
                        let mut held_stamp = stamp;
                        let next = held_stamp.read().clone() + 1;
                        held_stamp.set(next);
                    }
                    }
                },
                Err(error) => {
                    let mut held_error = form_error;
                    held_error.set(Some(error.to_string()));
                }
            }
            let mut busy = recording;
            busy.set(false);
        });
    };
    let port_handoff = handoff_port.clone();
    let port_list_handoff = port.clone();
    let scope_handoff = scope_now.clone();
    let access_handoff = access.clone();
    let can_handoff_submit = can_handoff;
    let actor_handoff = actor_id.clone();
    let live_scope_handoff = scope_sig;
    let handoff_rows = rows.clone();
    let handoff_submit = use_callback(move |_: MouseEvent| {
        if handoff_busy.read().clone() {
            return;
        }
        let Some(target) = handoff_target.read().clone() else {
            return;
        };
        let Some(row) = handoff_rows.iter().find(|row| row.id == target) else {
            let mut held_error = handoff_error;
            held_error.set(Some("Reload the candidate before handing off to CRM.".to_owned()));
            return;
        };
        if !handoff_ready(
            &access_handoff,
            can_handoff_submit,
            actor_handoff.as_deref(),
            row,
        ) {
            let mut held_error = handoff_error;
            held_error.set(Some("Reload the candidate before handing off to CRM.".to_owned()));
            return;
        };
        let fresh = match build_handoff_candidate(
            row,
            handoff_consent.read().clone(),
            &handoff_reason.read().clone(),
            &handoff_due.read().clone(),
        ) {
            Ok(fresh) => fresh,
            Err(error) => {
                let mut held_error = handoff_error;
                held_error.set(Some(error));
                return;
            }
        };
        let held = pending_handoff.read().clone();
        let built = match held {
            Some((held_id, held)) if held_id == row.id && same_handoff(&held, &fresh) => held,
            _ => fresh,
        };
        let target_id = row.id.clone();
        let mut busy = handoff_busy;
        busy.set(true);
        let mut held_pending = pending_handoff;
        held_pending.set(Some((target_id.clone(), built.clone())));
        let mut held_error = handoff_error;
        held_error.set(None);
        let mut held_outcome = handoff_outcome;
        held_outcome.set(None);
        let p = port_handoff.clone();
        let list_p = port_list_handoff.clone();
        let scope_at = scope_handoff.clone();
        let live_scope = live_scope_handoff;
        spawn(async move {
            let handed = p.handoff_candidate(&target_id, &built).await;
            if live_scope.peek().clone() != scope_at {
                let mut busy = handoff_busy;
                busy.set(false);
                return;
            }
            match handed {
                Ok(receipt) => {
                    let lead = handoff_verified(&target_id, &built, &receipt);
                    let listed = list_p.list_candidates().await;
                    if live_scope.peek().clone() != scope_at {
                        let mut busy = handoff_busy;
                        busy.set(false);
                        return;
                    }
                    match listed {
                        Ok(readback) => {
                            let persisted = lead.as_ref().and_then(|lead| {
                                readback
                                    .iter()
                                    .find(|row| row.id == target_id)
                                    .filter(|row| {
                                        candidate_handoff(row)
                                            == CandidateHandoff::Done(lead.clone())
                                    })
                                    .map(|_| lead.clone())
                            });
                            match persisted {
                                Some(lead) => {
                                    let mut held_outcome = handoff_outcome;
                                    held_outcome.set(Some(format!(
                                        "Handed off as CRM lead {lead}."
                                    )));
                                    let mut held_consent = handoff_consent;
                                    held_consent.set(false);
                                    let mut held_pending = pending_handoff;
                                    held_pending.set(None);
                                }
                                None => {
                                    let mut held_error = handoff_error;
                                    held_error.set(Some(
                                        "CRM handoff could not be verified. Reload candidates before retrying."
                                            .to_owned(),
                                    ));
                                }
                            }
                        }
                        Err(error) => {
                            let mut held_error = handoff_error;
                            held_error.set(Some(error.to_string()));
                        }
                    }
                    let mut held_stamp = stamp;
                    let next = held_stamp.read().clone() + 1;
                    held_stamp.set(next);
                }
                Err(error) => {
                    let mut held_error = handoff_error;
                    held_error.set(Some(error.to_string()));
                }
            }
            let mut busy = handoff_busy;
            busy.set(false);
        });
    });
    let form_error_now = form_error.read().clone();
    let busy_now = recording.read().clone();
    let handoff_target_now = handoff_target.read().clone();
    let handoff_consent_now = handoff_consent.read().clone();
    let handoff_error_now = handoff_error.read().clone();
    let handoff_outcome_now = handoff_outcome.read().clone();
    let handoff_busy_now = handoff_busy.read().clone();
    rsx! {
    div { class: "marketing-root",
        style { "{CSS}" }
        section { class: "marketing-card", aria_label: "Lead candidates",
            h2 { class: "marketing-h2", "Lead candidates" }
            p { class: "marketing-muted", "Candidates captured in your current workspace scope. Newest workspace activity is shown by the server order." }
            if !visible {
                p { class: "marketing-muted", "Lead candidates are not available in this workspace." }
            }
            if waiting && visible {
                p { class: "marketing-muted", "Loading lead candidates…" }
            }
            if cleared_now {
                p { class: "marketing-muted", "Lead candidates are not available in this workspace." }
                button {
                    class: "marketing-button",
                    r#type: "button",
                    onclick: retry,
                    "Retry"
                }
            }
            if let Some(message) = list_error {
                p { class: "marketing-error", role: "alert", "{message}" }
                button {
                    class: "marketing-button",
                    r#type: "button",
                    onclick: retry,
                    "Retry"
                }
            }
            if visible && rows.is_empty() && scoped_rows.map_or(false, |rows| rows.is_ok()) {
                p { class: "marketing-muted", "No lead candidates captured yet." }
            }
            ol { class: "marketing-timeline",
                for candidate in &rows {
                    li { key: "{candidate.id}", class: "marketing-timeline-item",
                        strong { "{candidate.contact_name}" }
                        div { class: "marketing-muted",
                            "{candidate.form_name} · {candidate.status} · revision {candidate.version}"
                        }
                        div { class: "marketing-muted", "{candidate_first_touch_line(candidate)}" }
                        p { "{candidate.brief}" }
                        div { class: "marketing-muted", "{handoff_line(candidate)}" }
                        if let Some(href) = handoff_href(&holding_slug, candidate) {
                            a { class: "marketing-button", href: "{href}", "Open candidate to hand off to CRM" }
                        }
                        if handoff_ready(&access, can_handoff, actor_id.as_deref(), candidate) {
                            button {
                                class: "marketing-button",
                                r#type: "button",
                                disabled: handoff_busy_now,
                                onclick: {
                                    let id = candidate.id.clone();
                                    move |_| {
                                        let switching =
                                            handoff_target.read().clone().as_deref() != Some(id.as_str());
                                        let mut held = handoff_target;
                                        held.set(Some(id.clone()));
                                        if switching {
                                            let mut held_consent = handoff_consent;
                                            held_consent.set(false);
                                            let mut held_reason = handoff_reason;
                                            held_reason.set(String::new());
                                            let mut held_due = handoff_due;
                                            held_due.set(String::new());
                                        }
                                        let mut held_error = handoff_error;
                                        held_error.set(None);
                                        let mut held_outcome = handoff_outcome;
                                        held_outcome.set(None);
                                    }
                                },
                                "Hand off to CRM"
                            }
                        }
                        if handoff_target_now.as_deref() == Some(candidate.id.as_str()) {
                            div { class: "marketing-muted",
                                "Recorded consent: {candidate.consent_evidence}"
                            }
                            if handoff_ready(&access, can_handoff, actor_id.as_deref(), candidate) {
                                label { class: "marketing-form-label",
                                    input {
                                        r#type: "checkbox",
                                        checked: handoff_consent_now,
                                        disabled: handoff_busy_now,
                                        onchange: move |_| {
                                            let now = handoff_consent.read().clone();
                                            handoff_consent.set(!now);
                                        },
                                    }
                                    " I confirm this candidate consented to CRM handoff."
                                }
                                label { class: "marketing-form-label",
                                    "Handoff reason"
                                    input {
                                        class: "marketing-input",
                                        r#type: "text",
                                        value: "{handoff_reason.read().clone()}",
                                        maxlength: "3000",
                                        disabled: handoff_busy_now,
                                        oninput: move |event| handoff_reason.set(event.value()),
                                    }
                                }
                                label { class: "marketing-form-label",
                                    "CRM follow-up due date (optional, YYYY-MM-DD)"
                                    input {
                                        class: "marketing-input",
                                        r#type: "text",
                                        value: "{handoff_due.read().clone()}",
                                        maxlength: "10",
                                        disabled: handoff_busy_now,
                                        oninput: move |event| handoff_due.set(event.value()),
                                    }
                                }
                                button {
                                    class: "marketing-button",
                                    r#type: "button",
                                    disabled: handoff_busy_now,
                                    onclick: {
                                        let submit = handoff_submit;
                                        move |event| submit.call(event)
                                    },
                                    if handoff_busy_now { "Handing off…" } else { "Submit CRM handoff" }
                                }
                            }
                            if let Some(message) = &handoff_error_now {
                                p { class: "marketing-error", role: "alert", "{message}" }
                            }
                            if let Some(outcome) = &handoff_outcome_now {
                                p { class: "marketing-muted", "{outcome}" }
                            }
                        }
                    }
                }
            }
        }
        if can_capture {
            section { class: "marketing-card", aria_label: "Capture lead candidate",
                h2 { class: "marketing-h2", "Capture lead candidate" }
                label { class: "marketing-form-label",
                    "Form ID"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_form_id.read().clone()}",
                        maxlength: "200",
                        oninput: move |event| f_form_id.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Form version"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_form_version.read().clone()}",
                        maxlength: "20",
                        oninput: move |event| f_form_version.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Branch ID"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_branch_id.read().clone()}",
                        maxlength: "200",
                        oninput: move |event| f_branch_id.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Contact name"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_contact_name.read().clone()}",
                        maxlength: "160",
                        oninput: move |event| f_contact_name.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Contact detail"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_contact_detail.read().clone()}",
                        maxlength: "3000",
                        oninput: move |event| f_contact_detail.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Consent evidence"
                    textarea {
                        class: "marketing-input",
                        value: "{f_consent.read().clone()}",
                        maxlength: "3000",
                        oninput: move |event| f_consent.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Campaign ID"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_campaign_id.read().clone()}",
                        maxlength: "200",
                        oninput: move |event| f_campaign_id.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "First-touch attribution key (for example source)"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_attr_key.read().clone()}",
                        maxlength: "200",
                        oninput: move |event| f_attr_key.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "First-touch attribution value"
                    input {
                        class: "marketing-input",
                        r#type: "text",
                        value: "{f_attr_value.read().clone()}",
                        maxlength: "300",
                        oninput: move |event| f_attr_value.set(event.value()),
                    }
                }
                label { class: "marketing-form-label",
                    "Brief"
                    textarea {
                        class: "marketing-input",
                        value: "{f_brief.read().clone()}",
                        maxlength: "3000",
                        oninput: move |event| f_brief.set(event.value()),
                    }
                }
                if let Some(message) = form_error_now {
                    p { class: "marketing-error", role: "alert", "{message}" }
                }
                button {
                    class: "marketing-button",
                    r#type: "button",
                    disabled: busy_now,
                    onclick: submit,
                    if busy_now { "Capturing…" } else { "Capture candidate" }
                }
            }
        }
    }
    }
}

fn candidate(attribution: BTreeMap<String, String>) -> CandidateRow {
    CandidateRow {
        id: "cand-1".to_owned(),
        status: "pending".to_owned(),
        version: 1,
        form_id: "form-1".to_owned(),
        form_version: 2,
        form_name: "Quote form".to_owned(),
        branch_id: "br1".to_owned(),
        department_id: None,
        contact_name: "Som Chai".to_owned(),
        contact_detail: "som@test.example".to_owned(),
        consent_evidence: "consented on call".to_owned(),
        attribution,
        brief: "wants a quote".to_owned(),
        created_at: 10,
        updated_at: 10,
        created_by: "creator-1".to_owned(),
        crm_lead_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribution_carries_campaign_and_source_together() {
        assert_eq!(
            attribution_with_campaign("source", " form ", " camp-1 ").unwrap(),
            BTreeMap::from([
                ("campaignId".to_owned(), "camp-1".to_owned()),
                ("source".to_owned(), "form".to_owned()),
            ])
        );
        assert_eq!(
            attribution_with_campaign("", "", "camp-2").unwrap(),
            BTreeMap::from([("campaignId".to_owned(), "camp-2".to_owned())])
        );
        assert_eq!(
            attribution_with_campaign("campaignId", "camp-3", "").unwrap(),
            BTreeMap::from([("campaignId".to_owned(), "camp-3".to_owned())])
        );
        assert!(attribution_with_campaign("source", "form", "  ")
            .unwrap()
            .get("campaignId")
            .is_none());
    }

    #[test]
    fn attribution_rejects_conflicting_campaign_duplicates() {
        assert!(attribution_with_campaign("campaignId", "camp-1", "camp-2").is_err());
        assert_eq!(
            attribution_with_campaign("campaignId", " camp-1 ", "camp-1").unwrap(),
            BTreeMap::from([("campaignId".to_owned(), "camp-1".to_owned())])
        );
        assert_eq!(
            attribution_with_campaign("campaignId", "", "camp-1").unwrap(),
            BTreeMap::from([("campaignId".to_owned(), "camp-1".to_owned())])
        );
    }

    #[test]
    fn candidate_visibility_requires_company_and_read() {
        assert!(candidate_visible("co1", true));
        assert!(!candidate_visible("", true));
        assert!(!candidate_visible("co1", false));
        assert!(CandidateAccess {
            company_id: "co1".to_owned(),
            can_read: true,
            can_write: false,
        }
        .visible());
        assert!(!capture_ready(false));
        assert!(capture_ready(true));
    }

    #[test]
    fn first_touch_line_preserves_campaign_and_source() {
        let both = candidate(BTreeMap::from([
            ("campaignId".to_owned(), "camp-1".to_owned()),
            ("source".to_owned(), "form".to_owned()),
        ]));
        assert_eq!(
            candidate_first_touch_line(&both),
            "First touch: campaign camp-1 · source form"
        );
        let campaign_only = candidate(BTreeMap::from([(
            "campaignId".to_owned(),
            "camp-2".to_owned(),
        )]));
        assert_eq!(
            candidate_first_touch_line(&campaign_only),
            "First touch: campaign camp-2"
        );
        let empty = candidate(BTreeMap::new());
        assert_eq!(
            candidate_first_touch_line(&empty),
            "No first-touch attribution recorded."
        );
    }

    #[test]
    fn candidate_handoff_preview_opens_only_pending_scoped_rows() {
        let mut pending = candidate(BTreeMap::new());
        assert_eq!(
            candidate_handoff(&pending),
            CandidateHandoff::Open("cand-1".to_owned())
        );
        assert_eq!(handoff_line(&pending), "Pending CRM handoff.");
        assert_eq!(
            handoff_href("acme", &pending),
            Some("/holdings/acme/customers-sales/sales/pipeline/cand-1".to_owned())
        );
        pending.crm_lead_id = Some("lead-9".to_owned());
        assert_eq!(candidate_handoff(&pending), CandidateHandoff::Blocked);
        assert_eq!(handoff_href("acme", &pending), None);
        let mut handed = candidate(BTreeMap::new());
        handed.status = "handed_off".to_owned();
        handed.version = 2;
        assert_eq!(candidate_handoff(&handed), CandidateHandoff::Blocked);
        handed.crm_lead_id = Some("lead-9".to_owned());
        assert_eq!(
            candidate_handoff(&handed),
            CandidateHandoff::Done("lead-9".to_owned())
        );
        assert_eq!(handoff_line(&handed), "Handed off as CRM lead lead-9.");
        assert_eq!(handoff_href("acme", &handed), None);
        let mut rejected = handed.clone();
        rejected.status = "rejected".to_owned();
        assert_eq!(candidate_handoff(&rejected), CandidateHandoff::Blocked);
        assert_eq!(handoff_href("acme", &rejected), None);
    }

    #[test]
    fn candidate_href_uses_shell_pipeline_route_not_legacy_link() {
        assert_eq!(
            candidate_href("acme", "cand-1"),
            Some("/holdings/acme/customers-sales/sales/pipeline/cand-1".to_owned())
        );
        assert_eq!(candidate_href("Acme", "cand-1"), None);
        assert_eq!(candidate_href("acme", ""), None);
    }

    #[test]
    fn handoff_ready_requires_visible_write_and_open_candidate() {
        let access = CandidateAccess {
            company_id: "co1".to_owned(),
            can_read: true,
            can_write: true,
        };
        let pending = candidate(BTreeMap::new());
        assert!(handoff_ready(&access, true, Some("actor-2"), &pending));
        assert!(!handoff_ready(
            &CandidateAccess {
                can_write: false,
                ..access.clone()
            },
            true,
            Some("actor-2"),
            &pending
        ));
        assert!(!handoff_ready(&access, false, Some("actor-2"), &pending));
        assert!(!handoff_ready(&access, true, Some("creator-1"), &pending));
        assert!(!handoff_ready(&access, true, Some(" creator-1 "), &pending));
        assert!(!handoff_ready(&access, true, None, &pending));
        assert!(!handoff_ready(&access, true, Some("  "), &pending));
        let mut unowned = pending.clone();
        unowned.created_by = String::new();
        assert!(!handoff_ready(&access, true, Some("actor-2"), &unowned));
        assert!(!handoff_ready(
            &CandidateAccess {
                can_read: false,
                ..access.clone()
            },
            true,
            Some("actor-2"),
            &pending
        ));
        let mut handed = pending.clone();
        handed.status = "handed_off".to_owned();
        handed.crm_lead_id = Some("lead-9".to_owned());
        assert!(!handoff_ready(&access, true, Some("actor-2"), &handed));
    }

    #[test]
    fn handoff_build_requires_explicit_consent_and_versions_the_row() {
        let pending = candidate(BTreeMap::new());
        assert!(build_handoff_candidate(&pending, false, "Consent reviewed", "").is_err());
        let built = build_handoff_candidate(&pending, true, " Consent reviewed ", "").unwrap();
        assert_eq!(built.expected_version, 1);
        assert_eq!(built.reason, "Consent reviewed");
        assert_eq!(built.due_date, None);
        let mut no_consent = pending.clone();
        no_consent.consent_evidence = " x ".to_owned();
        assert!(build_handoff_candidate(&no_consent, true, "Consent reviewed", "").is_err());
        let mut handed = pending.clone();
        handed.status = "handed_off".to_owned();
        assert!(build_handoff_candidate(&handed, true, "Consent reviewed", "").is_err());
        assert!(build_handoff_candidate(&pending, true, "ab", "").is_err());
        assert!(build_handoff_candidate(&pending, true, "Consent reviewed", "2026-02-29").is_err());
        assert!(build_handoff_candidate(&pending, true, "Consent reviewed", "2026-3-08").is_err());
        let dated =
            build_handoff_candidate(&pending, true, "Consent reviewed", " 2028-02-29 ").unwrap();
        assert_eq!(dated.due_date, Some("2028-02-29".to_owned()));
    }

    #[test]
    fn handoff_receipt_must_match_versioned_submit() {
        let pending = candidate(BTreeMap::new());
        let built = build_handoff_candidate(&pending, true, "Consent reviewed", "").unwrap();
        let receipt = HandoffReceipt {
            id: "cand-1".to_owned(),
            status: "handed_off".to_owned(),
            version: 2,
            crm_lead_id: "lead-9".to_owned(),
        };
        assert_eq!(
            handoff_verified("cand-1", &built, &receipt),
            Some("lead-9".to_owned())
        );
        let stale = HandoffReceipt {
            version: 1,
            ..receipt.clone()
        };
        assert_eq!(handoff_verified("cand-1", &built, &stale), None);
        let pending_receipt = HandoffReceipt {
            status: "pending".to_owned(),
            ..receipt.clone()
        };
        assert_eq!(handoff_verified("cand-1", &built, &pending_receipt), None);
        let leadless = HandoffReceipt {
            crm_lead_id: String::new(),
            ..receipt
        };
        assert_eq!(handoff_verified("cand-1", &built, &leadless), None);
    }
}
