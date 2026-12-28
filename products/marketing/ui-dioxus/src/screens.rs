use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use dioxus::prelude::*;

use crate::feature_engagement::EngagementPort;
use crate::port::{
    EngagementError, EngagementEvent, EngagementReceipt, MarketingEngagementPort,
    RecordEngagement, TimelinePage, append_timeline, build_record_engagement, engagement_meta,
    engagement_roi_lines, engagement_title,
};

#[cfg(feature = "blitz")]
const CSS: &str = include_str!("marketing.css");
#[cfg(not(feature = "blitz"))]
const CSS: &str = include_str!("marketing.css");

fn recordable_version(signal: i64, page_version: Option<i64>) -> i64 {
    page_version.map_or(signal, |page| page.max(signal))
}

pub fn engagement_record_allowed(
    record_enabled: bool,
    loaded: bool,
    status: &str,
    version: i64,
) -> bool {
    record_enabled && loaded && engagement_can_record(status, version)
}

fn same_content(left: &RecordEngagement, right: &RecordEngagement) -> bool {
    left.event_type == right.event_type
        && left.channel == right.channel
        && left.reason == right.reason
}

enum RetryAction {
    Send(RecordEngagement),
    AlreadyRecorded,
    HeldConflict,
}

fn held_recorded(held: &RecordEngagement, rows: &[EngagementEvent]) -> bool {
    rows.iter().any(|event| {
        event.version == held.expected_version + 1
            && event.event_type == held.event_type
            && event.channel == held.channel
            && event.evidence == held.reason
    })
}

fn persisted_engagement(
    candidate_id: &str,
    built: &RecordEngagement,
    receipt: &EngagementReceipt,
    page: &TimelinePage,
) -> bool {
    receipt.id == candidate_id
        && receipt.version == built.expected_version + 1
        && page.candidate_id == candidate_id
        && page.candidate_version == receipt.version
        && held_recorded(built, &page.items)
}

fn retry_action(
    pending: &Option<RecordEngagement>,
    fresh: &RecordEngagement,
    version_now: i64,
    rows: &[EngagementEvent],
) -> RetryAction {
    match pending {
        Some(held) if same_content(held, fresh) => {
            if version_now > held.expected_version {
                if held_recorded(held, rows) {
                    RetryAction::AlreadyRecorded
                } else {
                    RetryAction::HeldConflict
                }
            } else {
                RetryAction::Send(held.clone())
            }
        }
        _ => RetryAction::Send(fresh.clone()),
    }
}

pub fn engagement_rows(first: &TimelinePage, older: &[EngagementEvent]) -> Vec<EngagementEvent> {
    let mut merged = append_timeline(&first.items, &TimelinePage {
        candidate_id: first.candidate_id.clone(),
        candidate_status: first.candidate_status.clone(),
        candidate_version: first.candidate_version,
        items: older.to_vec(),
        next_cursor_version: None,
        roi: first.roi.clone(),
    });
    merged.sort_by(|left, right| right.version.cmp(&left.version));
    merged
}

pub fn engagement_cleared(error: &EngagementError) -> bool {
    matches!(
        error,
        EngagementError::Unauthorized | EngagementError::Denied(_) | EngagementError::NotFound
    )
}

pub fn engagement_can_record(status: &str, version: i64) -> bool {
    status == "pending" && version >= 1
}

static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn MarketingEngagementPort>, String)>>> =
    OnceLock::new();
static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn MarketingEngagementPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let stamp = port.scope_stamp();
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak, _)| weak.upgrade().is_some());
    if let Some((id, weak, seen)) = scopes.get(&key) {
        if seen == &stamp {
            if let Some(live) = weak.upgrade() {
                if Arc::ptr_eq(&live, port) {
                    return *id;
                }
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port), stamp));
    id
}

#[component]
pub fn EngagementTimelinePanel(
    port: EngagementPort,
    candidate_id: String,
    candidate_version: i64,
    candidate_status: String,
    can_write: bool,
    record_enabled: bool,
    on_recorded_version: Option<Callback<i64>>,
) -> Element {
    let port = port.0;
    let mut stamp = use_signal(|| 0_i64);
    let mut version = use_signal(|| candidate_version);
    let mut status = use_signal(|| candidate_status.clone());
    let mut extra = use_signal(Vec::<EngagementEvent>::new);
    let mut next_cursor = use_signal(|| None::<i64>);
    let mut older_loading = use_signal(|| false);
    let mut load_error = use_signal(|| None::<String>);
    let mut f_event = use_signal(String::new);
    let mut f_channel = use_signal(String::new);
    let mut f_reason = use_signal(String::new);
    let mut form_error = use_signal(|| None::<String>);
    let mut recording = use_signal(|| false);
    let mut pending_retry = use_signal(|| None::<RecordEngagement>);
    let mut scope_sig = use_signal(|| port_scope(&port));
    let scope_now = port_scope(&port);
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now);
        let mut held = extra;
        held.set(Vec::new());
        let mut held = next_cursor;
        held.set(None);
        let mut held = f_event;
        held.set(String::new());
        let mut held = f_channel;
        held.set(String::new());
        let mut held = f_reason;
        held.set(String::new());
        let mut held = form_error;
        held.set(None);
        let mut held = load_error;
        held.set(None);
        let mut held = status;
        held.set(candidate_status.clone());
        let mut held = version;
        held.set(candidate_version);
    }
    let first_port = port.clone();
    let first_candidate = candidate_id.clone();
    let first = use_resource(move || {
        let p = first_port.clone();
        let candidate = first_candidate.clone();
        async move {
            let fetched = *scope_sig.read();
            let _ = stamp.read().clone();
            (fetched, p.get_timeline(&candidate, 50, None).await)
        }
    });
    let snapshot = first.read();
    let scoped_page: Option<&Result<TimelinePage, EngagementError>> = match (*snapshot).as_ref() {
        Some((tag, result)) if *tag == scope_now => Some(result),
        _ => None,
    };
    let waiting = scoped_page.is_none() && snapshot.is_none();
    let cleared_now = matches!(scoped_page, Some(Err(error)) if engagement_cleared(error));
    let error_text = match scoped_page {
        Some(Err(error)) if !engagement_cleared(error) => Some(error.to_string()),
        _ => None,
    };
    let page_owned: Option<TimelinePage> = match scoped_page {
        Some(Ok(page)) => Some(page.clone()),
        _ => None,
    };
    let rows: Vec<EngagementEvent> = match &page_owned {
        Some(page) => engagement_rows(page, &extra.read().clone()),
        None => Vec::new(),
    };
    let cursor_now = match &page_owned {
        Some(page) => page.next_cursor_version.or_else(|| {
            if extra.read().is_empty() {
                None
            } else {
                next_cursor.read().clone()
            }
        }),
        None => None,
    };
    let status_now = match &page_owned {
        Some(page) => page.candidate_status.clone(),
        None => status.read().clone(),
    };
    let version_now = recordable_version(
        version.read().clone(),
        page_owned.as_ref().map(|page| page.candidate_version),
    );
    let can_record = can_write
        && engagement_record_allowed(
            record_enabled,
            page_owned.is_some(),
            &status_now,
            version_now,
        );
    let port_more = port.clone();
    let candidate_more = candidate_id.clone();
    let load_older = move |_: MouseEvent| {
        let Some(cursor) = cursor_now else {
            return;
        };
        if older_loading.read().clone() {
            return;
        }
        let p = port_more.clone();
        let candidate = candidate_more.clone();
        let scope_at = scope_now;
        spawn(async move {
            let mut loading = older_loading;
            loading.set(true);
            let result = p.get_timeline(&candidate, 50, Some(cursor)).await;
            if port_scope(&p) != scope_at {
                let mut loading = older_loading;
                loading.set(false);
                return;
            }
            match result {
                Ok(page) => {
                    let merged = append_timeline(&extra.read().clone(), &page);
                    let mut held = extra;
                    held.set(merged);
                    let mut held_cursor = next_cursor;
                    held_cursor.set(page.next_cursor_version);
                    let mut held_error = load_error;
                    held_error.set(None);
                }
                Err(error) => {
                    let mut held_error = load_error;
                    held_error.set(Some(error.to_string()));
                }
            }
            let mut loading = older_loading;
            loading.set(false);
        });
    };
    let retry_port_stamp = stamp;
    let retry = move |_: MouseEvent| {
        let mut held = retry_port_stamp;
        let next = *held.read() + 1;
        held.set(next);
    };
    let port_submit = port.clone();
    let candidate_submit = candidate_id.clone();
    let rows_submit = rows.clone();
    let recorded_callback = on_recorded_version.clone();
    let submit = move |_: MouseEvent| {
        if recording.read().clone() {
            return;
        }
        let fresh = build_record_engagement(
            version_now,
            &f_event.read().clone(),
            &f_channel.read().clone(),
            &f_reason.read().clone(),
        );
        let fresh = match fresh {
            Ok(fresh) => fresh,
            Err(error) => {
                let mut held = form_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let built = match retry_action(
            &pending_retry.read().clone(),
            &fresh,
            version_now,
            &rows_submit,
        ) {
            RetryAction::Send(built) => built,
            RetryAction::HeldConflict => {
                let mut held_error = form_error;
                held_error.set(Some(
                    "conflict: candidate changed before this engagement was recorded; your entries were kept, review the timeline and edit before recording again"
                        .to_owned(),
                ));
                return;
            }
            RetryAction::AlreadyRecorded => {
                let mut held_pending = pending_retry;
                held_pending.set(None);
                let mut held_event = f_event;
                held_event.set(String::new());
                let mut held_channel = f_channel;
                held_channel.set(String::new());
                let mut held_reason = f_reason;
                held_reason.set(String::new());
                let mut held_error = form_error;
                held_error.set(None);
                return;
            }
        };
        let mut busy = recording;
        busy.set(true);
        let mut held_pending = pending_retry;
        held_pending.set(Some(built.clone()));
        let p = port_submit.clone();
        let candidate = candidate_submit.clone();
        let scope_at = scope_now;
        let recorded_callback = recorded_callback.clone();
        spawn(async move {
            let mut failed = form_error;
            failed.set(None);
            let recorded = p.record_engagement(&candidate, &built).await;
            if port_scope(&p) != scope_at {
                let mut busy = recording;
                busy.set(false);
                return;
            }
            match recorded {
                Ok(receipt) => match p.get_timeline(&candidate, 50, None).await {
                    Ok(page) if port_scope(&p) == scope_at => {
                        if !persisted_engagement(&candidate, &built, &receipt, &page) {
                            let mut held_version = version;
                            held_version.set(page.candidate_version);
                            let mut held = form_error;
                            held.set(Some(
                                "conflict: recorded engagement was not confirmed in the persisted timeline; your entries were kept, review the timeline before recording again"
                                    .to_owned(),
                            ));
                            let mut held_stamp = stamp;
                            let next = *held_stamp.read() + 1;
                            held_stamp.set(next);
                            let mut busy = recording;
                            busy.set(false);
                            return;
                        }
                        let recorded_version = receipt.version;
                        let mut held_version = version;
                        held_version.set(recorded_version);
                        if let Some(callback) = recorded_callback {
                            callback.call(recorded_version);
                        }
                        let mut held_event = f_event;
                        held_event.set(String::new());
                        let mut held_channel = f_channel;
                        held_channel.set(String::new());
                        let mut held_reason = f_reason;
                        held_reason.set(String::new());
                        let mut held_extra = extra;
                        held_extra.set(Vec::new());
                        let mut held_cursor = next_cursor;
                        held_cursor.set(None);
                        let mut held_status = status;
                        held_status.set(page.candidate_status.clone());
                        let mut held_pending = pending_retry;
                        held_pending.set(None);
                        let mut held_stamp = stamp;
                        let next = *held_stamp.read() + 1;
                        held_stamp.set(next);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        let mut held = form_error;
                        held.set(Some(error.to_string()));
                        let mut held_stamp = stamp;
                        let next = *held_stamp.read() + 1;
                        held_stamp.set(next);
                    }
                },
                Err(error) => {
                    let mut held = form_error;
                    held.set(Some(error.to_string()));
                    let mut held_stamp = stamp;
                    let next = *held_stamp.read() + 1;
                    held_stamp.set(next);
                }
            }
            let mut busy = recording;
            busy.set(false);
        });
    };
    let event_text = f_event.read().clone();
    let channel_text = f_channel.read().clone();
    let reason_text = f_reason.read().clone();
    let form_error_now = form_error.read().clone();
    let load_error_now = load_error.read().clone();
    let busy_now = recording.read().clone() || older_loading.read().clone();
    let page_line: Option<String> = page_owned.as_ref().map(|page| {
        format!(
            "Candidate status {} · revision {}",
            page.candidate_status, page.candidate_version
        )
    });
    let roi_lines: Vec<String> = page_owned
        .as_ref()
        .map(|page| engagement_roi_lines(page.roi.as_ref()))
        .unwrap_or_default();
    rsx! {
        div { class: "marketing-root",
            style { "{CSS}" }
            section { class: "marketing-card", aria_label: "Engagement activity timeline",
                h2 { class: "marketing-h2", "Engagement activity" }
                p { class: "marketing-muted", "Scoped to this lead candidate in your current workspace. Newest activity first." }
                if waiting {
                    p { class: "marketing-muted", "Loading engagement activity…" }
                }
                if cleared_now {
                    p { class: "marketing-muted", "Engagement activity is not available in this workspace." }
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        onclick: retry,
                        "Retry"
                    }
                }
                if let Some(message) = error_text {
                    p { class: "marketing-error", role: "alert", "{message}" }
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        onclick: retry,
                        "Retry"
                    }
                }
                if page_line.is_some() {
                    p { class: "marketing-muted", "{page_line.clone().unwrap_or_default()}" }
                }
                if rows.is_empty() && page_owned.is_some() {
                    p { class: "marketing-muted", "No engagement activity recorded yet." }
                }
                if page_owned.is_some() {
                    section { class: "marketing-card", aria_label: "Engagement ROI",
                        h3 { class: "marketing-h2", "ROI readback" }
                        for line in &roi_lines {
                            p { class: "marketing-muted", "{line}" }
                        }
                    }
                }
                ol { class: "marketing-timeline",
                    for event in &rows {
                        li { key: "{event.id}", class: "marketing-timeline-item",
                            strong { "{engagement_title(event)}" }
                            div { class: "marketing-muted", "{engagement_meta(event)}" }
                            p { "{event.evidence}" }
                            small { class: "marketing-muted", "by {event.actor_id}" }
                        }
                    }
                }
                if cursor_now.is_some() {
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        disabled: busy_now,
                        onclick: load_older,
                        if older_loading.read().clone() { "Loading…" } else { "Load older activity" }
                    }
                }
                if let Some(message) = load_error_now {
                    p { class: "marketing-error", role: "alert", "{message}" }
                }
            }
            if can_record {
                section { class: "marketing-card", aria_label: "Record engagement",
                    h2 { class: "marketing-h2", "Record engagement" }
                    label { class: "marketing-form-label",
                        "Event"
                        input {
                            class: "marketing-input",
                            r#type: "text",
                            value: "{event_text}",
                            maxlength: "80",
                            oninput: move |event| {
                                let mut held = f_event;
                                held.set(event.value());
                            },
                        }
                    }
                    label { class: "marketing-form-label",
                        "Channel"
                        input {
                            class: "marketing-input",
                            r#type: "text",
                            value: "{channel_text}",
                            maxlength: "80",
                            oninput: move |event| {
                                let mut held = f_channel;
                                held.set(event.value());
                            },
                        }
                    }
                    label { class: "marketing-form-label",
                        "Evidence"
                        textarea {
                            class: "marketing-input",
                            value: "{reason_text}",
                            maxlength: "3000",
                            oninput: move |event| {
                                let mut held = f_reason;
                                held.set(event.value());
                            },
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
                        if recording.read().clone() { "Recording…" } else { "Record engagement" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record_engagement_key;

    #[test]
    fn revoked_errors_clear_the_view() {
        assert!(engagement_cleared(&EngagementError::Unauthorized));
        assert!(engagement_cleared(&EngagementError::Denied("no".into())));
        assert!(engagement_cleared(&EngagementError::NotFound));
        assert!(!engagement_cleared(&EngagementError::Unavailable("down".into())));
        assert!(!engagement_cleared(&EngagementError::Invalid("bad".into())));
        assert!(!engagement_cleared(&EngagementError::Conflict("stale".into())));
    }

    #[test]
    fn record_gate_needs_pending_loaded_candidate() {
        assert!(engagement_can_record("pending", 1));
        assert!(!engagement_can_record("pending", 0));
        assert!(!engagement_can_record("qualified", 2));
        assert!(!engagement_can_record("", 2));
        assert!(engagement_record_allowed(true, true, "pending", 1));
        assert!(!engagement_record_allowed(false, true, "pending", 1));
        assert!(!engagement_record_allowed(true, false, "pending", 1));
        assert!(!engagement_record_allowed(true, true, "qualified", 2));
    }

    #[test]
    fn recordable_version_never_regresses_after_write() {
        assert_eq!(recordable_version(3, None), 3);
        assert_eq!(recordable_version(4, Some(3)), 4);
        assert_eq!(recordable_version(3, Some(4)), 4);
        assert_eq!(recordable_version(4, Some(4)), 4);
    }

    fn built(expected_version: i64, reason: &str) -> RecordEngagement {
        RecordEngagement {
            expected_version,
            event_type: "called".to_owned(),
            channel: "phone".to_owned(),
            reason: reason.to_owned(),
        }
    }

    fn recorded(version: i64, reason: &str) -> EngagementEvent {
        EngagementEvent {
            id: format!("cand-1-{version}"),
            candidate_id: "cand-1".to_owned(),
            version,
            event_type: "called".to_owned(),
            channel: "phone".to_owned(),
            evidence: reason.to_owned(),
            actor_id: "actor-1".to_owned(),
            created_at: version,
        }
    }

    #[test]
    fn unchanged_retry_after_acknowledged_write_is_not_resent_at_new_version() {
        let pending = built(3, "left a message");
        let fresh = built(4, "left a message");
        let rows = vec![recorded(4, "left a message")];
        match retry_action(&Some(pending), &fresh, 4, &rows) {
            RetryAction::AlreadyRecorded => {}
            RetryAction::Send(sent) => {
                panic!("unchanged retry must not send at version 4, sent {sent:?}")
            }
            RetryAction::HeldConflict => panic!("proven retry must not conflict"),
        }
    }

    #[test]
    fn unchanged_retry_before_refetch_preserves_original_command_key() {
        let pending = built(3, "left a message");
        let fresh = built(3, "left a message");
        match retry_action(&Some(pending.clone()), &fresh, 3, &[]) {
            RetryAction::Send(sent) => {
                assert_eq!(sent, pending);
                assert_eq!(
                    record_engagement_key("cand-1", &sent),
                    record_engagement_key("cand-1", &pending)
                );
            }
            RetryAction::AlreadyRecorded => panic!("retry at version 3 must send the held input"),
            RetryAction::HeldConflict => panic!("retry at version 3 must not conflict"),
        }
    }

    #[test]
    fn edited_retry_at_new_version_sends_the_fresh_input() {
        let pending = built(3, "left a message");
        let fresh = built(4, "spoke to the lead");
        match retry_action(&Some(pending), &fresh.clone(), 4, &[]) {
            RetryAction::Send(sent) => assert_eq!(sent, fresh),
            RetryAction::AlreadyRecorded => panic!("edited retry must send the fresh input"),
            RetryAction::HeldConflict => panic!("edited retry must not conflict"),
        }
    }

    #[test]
    fn first_submit_without_pending_sends_the_fresh_input() {
        let fresh = built(2, "left a message");
        match retry_action(&None, &fresh.clone(), 2, &[]) {
            RetryAction::Send(sent) => assert_eq!(sent, fresh),
            RetryAction::AlreadyRecorded => panic!("first submit must send the fresh input"),
            RetryAction::HeldConflict => panic!("first submit must not conflict"),
        }
    }

    #[test]
    fn unchanged_retry_after_conflicting_writer_retains_intent_without_sending() {
        let pending = built(3, "left a message");
        let fresh = built(4, "left a message");
        let rows = vec![recorded(4, "spoke to the lead")];
        match retry_action(&Some(pending), &fresh, 4, &rows) {
            RetryAction::HeldConflict => {}
            RetryAction::Send(sent) => {
                panic!("conflicting retry must not send, sent {sent:?}")
            }
            RetryAction::AlreadyRecorded => {
                panic!("conflicting writer content must not prove the held write")
            }
        }
    }

    #[test]
    fn version_advance_without_held_event_at_next_version_retains_intent() {
        let pending = built(3, "left a message");
        let fresh = built(5, "left a message");
        let rows = vec![recorded(5, "left a message"), recorded(4, "spoke to the lead")];
        match retry_action(&Some(pending), &fresh, 5, &rows) {
            RetryAction::HeldConflict => {}
            RetryAction::Send(sent) => panic!("unproven retry must not send, sent {sent:?}"),
            RetryAction::AlreadyRecorded => panic!("unproven retry must not clear as recorded"),
        }
    }

    #[test]
    fn held_event_at_next_version_proves_write_before_later_writer() {
        let pending = built(3, "left a message");
        let fresh = built(5, "left a message");
        let rows = vec![recorded(5, "spoke to the lead"), recorded(4, "left a message")];
        match retry_action(&Some(pending), &fresh, 5, &rows) {
            RetryAction::AlreadyRecorded => {}
            RetryAction::Send(sent) => panic!("proven retry must not send, sent {sent:?}"),
            RetryAction::HeldConflict => panic!("proven retry must not conflict"),
        }
    }

    fn page(candidate_version: i64, items: Vec<EngagementEvent>) -> TimelinePage {
        TimelinePage {
            candidate_id: "cand-1".to_owned(),
            candidate_status: "pending".to_owned(),
            candidate_version,
            items,
            next_cursor_version: None,
            roi: None,
        }
    }

    fn receipt(id: &str, version: i64) -> EngagementReceipt {
        EngagementReceipt {
            id: id.to_owned(),
            version,
        }
    }

    #[test]
    fn persisted_readback_matching_receipt_and_content_proves_write() {
        let sent = built(3, "left a message");
        let readback = page(4, vec![recorded(4, "left a message")]);
        assert!(persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-1", 4),
            &readback
        ));
    }

    #[test]
    fn persisted_readback_rejects_stale_later_and_conflicting_pages() {
        let sent = built(3, "left a message");
        let committed = receipt("cand-1", 4);
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(3, vec![recorded(3, "left a message")])
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(
                5,
                vec![
                    recorded(5, "spoke to the lead"),
                    recorded(4, "left a message")
                ]
            )
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(4, vec![recorded(4, "spoke to the lead")])
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(4, vec![])
        ));
    }

    #[test]
    fn persisted_readback_rejects_wrong_receipt_identity() {
        let sent = built(3, "left a message");
        let readback = page(4, vec![recorded(4, "left a message")]);
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-2", 4),
            &readback
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-1", 5),
            &readback
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-1", 3),
            &readback
        ));
    }
}
