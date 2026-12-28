use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::feature_engagement::{engagement_entry_visible, engagement_shell_route};
use crate::port::{
    CaptureCandidate, CandidateRow, EngagementError, MarketingLeadCandidatePort,
    build_capture_candidate,
};
use crate::screens::engagement_cleared;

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

fn panel_scope(port: &Arc<dyn MarketingLeadCandidatePort>, access: &CandidateAccess) -> String {
    format!(
        "{}|{}|{}|{}",
        port.scope_stamp(),
        access.company_id,
        access.can_read,
        access.can_write
    )
}

#[derive(Clone)]
pub struct LeadCandidatePort(pub Arc<dyn MarketingLeadCandidatePort>);

impl PartialEq for LeadCandidatePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
pub fn LeadCandidatesPanel(
    port: LeadCandidatePort,
    access: CandidateAccess,
    holding_slug: String,
) -> Element {
    let port = port.0;
    let mut stamp = use_signal(|| 0_i64);
    let mut f_form_id = use_signal(String::new);
    let mut f_form_version = use_signal(String::new);
    let mut f_branch_id = use_signal(String::new);
    let mut f_contact_name = use_signal(String::new);
    let mut f_contact_detail = use_signal(String::new);
    let mut f_consent = use_signal(String::new);
    let mut f_attr_key = use_signal(String::new);
    let mut f_attr_value = use_signal(String::new);
    let mut f_brief = use_signal(String::new);
    let mut form_error = use_signal(|| None::<String>);
    let mut recording = use_signal(|| false);
    let mut pending_retry = use_signal(|| None::<CaptureCandidate>);
    let scope_now = panel_scope(&port, &access);
    let mut scope_sig = use_signal(|| panel_scope(&port, &access));
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        form_error.set(None);
        pending_retry.set(None);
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
    let access_submit = access.clone();
    let submit = move |_: MouseEvent| {
        if recording.read().clone() {
            return;
        }
        let form_version = f_form_version.read().trim().parse::<i64>().unwrap_or(0);
        let mut attribution = BTreeMap::new();
        let attr_key = f_attr_key.read().trim().to_owned();
        let attr_value = f_attr_value.read().trim().to_owned();
        if !attr_key.is_empty() || !attr_value.is_empty() {
            attribution.insert(attr_key, attr_value);
        }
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
        let access_at = access_submit.clone();
        spawn(async move {
            let captured = p.capture_candidate(&built).await;
            if panel_scope(&p, &access_at) != scope_at {
                let mut busy = recording;
                busy.set(false);
                return;
            }
            match captured {
                Ok(_receipt) => match p.list_candidates().await {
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
    let form_error_now = form_error.read().clone();
    let busy_now = recording.read().clone();
    rsx! {
    div { class: "marketing-root",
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
                    "First-touch attribution key (for example campaignId)"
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
        crm_lead_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
