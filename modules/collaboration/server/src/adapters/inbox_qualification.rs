//! Signed-read qualification for the Inbox page projection.
//!
//! Pure mirror of the TypeScript `resolveCandidate` / `inboxPage` /
//! `changeInboxState` rules (native `qualify_candidate` / `qualify_page`
//! / `qualify_state_change` in this module). The caller (the PostgreSQL
//! unit) supplies owner-signed proofs evaluated on its own connection —
//! notice existence, the versioned calendar appointment plus recipient
//! verdict, and the owning workspace's visible-notification verdict —
//! and this module decides, row by row, whether a candidate is shown,
//! dropped, replaced by its native Field item, or fails the read.
//! No proof is ever invented here, and no actor module list is consulted:
//! an employee with `modules=[]` qualifies personal deliveries exactly
//! as the TypeScript reader does, while owner-only rows stand or fall
//! with their delegate verdict alone.
use crate::adapters::inbox_http::{InboxItemData, js_trim, utf16_window};
use crate::adapters::inbox_pg::InboxCursor;
use crate::adapters::inbox_targets::{encode_uri_component, source_record_label};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Retained `staffNotificationSourceTypes` from `domain/staff-notifications.ts`,
/// in declaration order. `field_service_order` is a member, but the legacy
/// branch below throws before the membership check is ever reached.
pub const STAFF_NOTIFICATION_SOURCE_TYPES: &[&str] = &[
    "invoice",
    "journal",
    "organization_change",
    "company_business_acceptance",
    "customer_identity",
    "customer_duplicate",
    "customer_access",
    "support_sla_alert",
    "support_incident",
    "support_policy",
    "support_ticket",
    "support_session",
    "iam_access_review",
    "payroll_correction",
    "payroll_advance",
    "staff_task_alert",
    "maintenance_work",
    "maintenance_plan",
    "project_handoff",
    "field_service_order",
    "commerce_order",
    "collaboration_action",
    "operational_exception",
    "learning_assignment",
    "benefit_election",
    "talent_application",
    "marketing_candidate",
    "manufacturing_order",
    "crm_lead",
    "crm_activity",
    "landed_cost",
    "stock_count",
    "customer_followup",
    "supplier_bill",
    "procurement_rfq",
    "supplier_promise",
    "inventory_transit",
    "quality_hold",
    "quality_alert",
    "supplier_batch",
    "refund",
    "legal",
    "retirement_clearance",
    "roster_week",
    "roster_request",
    "roster_coverage",
    "overtime",
    "leave",
    "leave_cancellation",
    "expense",
    "request",
    "task",
    "post",
    "handbook",
    "handbook_article",
];

pub fn is_staff_notification_source_type(source_type: &str) -> bool {
    STAFF_NOTIFICATION_SOURCE_TYPES.contains(&source_type)
}

/// One candidate delivery row plus its optional native Field projection.
#[derive(Clone, Debug)]
pub struct CandidateFacts {
    pub id: String,
    pub event_id: String,
    pub delivered_at: i64,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub category: String,
    pub preview: String,
    pub native_field_item: Option<Value>,
}

/// Owner-signed proofs for one candidate, evaluated by the caller on its
/// connection. Absence of a proof is a drop, never a guess.
#[derive(Clone, Debug, Default)]
pub struct ResolveProofs {
    /// `noticeExists` verdict for `source_type == "notice"`.
    pub notice_exists: bool,
    /// Versioned `calendarAppointment` identity `(id, version)`.
    pub appointment: Option<(String, i32)>,
    /// `calendarRecipient` verdict for `calendar_appointment` rows.
    pub invited: bool,
    /// `visibleNotifications` verdict `(href, source)` for staff rows.
    pub visible: Option<(Option<String>, Option<Value>)>,
}

/// Qualification outcome for one candidate, mirroring `resolveCandidate`.
#[derive(Clone, Debug)]
pub enum CandidateVerdict {
    /// The row disappears from the page (and from summary counts).
    Drop,
    /// The native Field item replaces the row verbatim.
    Native(Value),
    /// A legacy row projected with its destination.
    Item(Box<InboxItemData>),
}

fn item(facts: &CandidateFacts, href: Option<String>, source: Option<Value>) -> InboxItemData {
    InboxItemData {
        id: facts.id.clone(),
        event_id: facts.event_id.clone(),
        category: facts.category.clone(),
        message: facts.preview.clone(),
        href,
        created_at: facts.delivered_at,
        read_at: facts.read_at,
        archived_at: facts.archived_at,
        source_type: facts.source_type.clone(),
        source_id: facts.source_id.clone(),
        source,
    }
}

/// Mirror of TS `resolveCandidate`: native items pass through, a legacy
/// Field row fails the whole read with 503, notices and calendar rows are
/// proved locally, unknown types drop before any owner verdict is read,
/// and staff rows stand or fall with the visible-notification verdict.
pub fn qualify_candidate(
    facts: &CandidateFacts,
    proofs: &ResolveProofs,
) -> Result<CandidateVerdict, BusinessError> {
    if let Some(native) = &facts.native_field_item {
        return Ok(CandidateVerdict::Native(native.clone()));
    }
    if facts.source_type == "field_service_order" {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_FIELD_INBOX_REQUIRED",
            "This Field Inbox operation requires its native owner.",
        ));
    }
    if facts.source_type == "notice" {
        return Ok(if proofs.notice_exists {
            CandidateVerdict::Item(Box::new(item(facts, None, None)))
        } else {
            CandidateVerdict::Drop
        });
    }
    if facts.source_type == "calendar_appointment" || facts.source_type == "calendar_removed" {
        let Some((id, version)) = &proofs.appointment else {
            return Ok(CandidateVerdict::Drop);
        };
        if facts.source_type == "calendar_removed" {
            return Ok(CandidateVerdict::Item(Box::new(item(facts, None, None))));
        }
        if !proofs.invited {
            return Ok(CandidateVerdict::Drop);
        }
        let href = format!(
            "/calendar?event=appointment:{}",
            encode_uri_component(&facts.source_id)
        );
        let source = json!({
            "kind": facts.source_type,
            "id": id,
            "version": version,
            "href": href,
            "label": source_record_label(&facts.source_type),
        });
        return Ok(CandidateVerdict::Item(Box::new(item(
            facts,
            Some(href),
            Some(source),
        ))));
    }
    if !is_staff_notification_source_type(&facts.source_type) {
        return Ok(CandidateVerdict::Drop);
    }
    Ok(match &proofs.visible {
        Some((Some(href), source)) => CandidateVerdict::Item(Box::new(item(
            facts,
            Some(href.clone()),
            source.clone(),
        ))),
        _ => CandidateVerdict::Drop,
    })
}

/// Raw page query as the TS application layer receives it, before the
/// stricter native HTTP ingress validation.
#[derive(Clone, Debug, Default)]
pub struct PageQueryInput<'a> {
    pub view: Option<&'a str>,
    pub category: Option<&'a str>,
    pub search: Option<&'a str>,
    pub cursor: Option<&'a str>,
    pub limit: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedPageQuery {
    pub all: bool,
    pub category: Option<String>,
    pub search: String,
    pub cursor: Option<InboxCursor>,
    pub limit: usize,
}

/// Mirror of the TS `inboxPage` normalization: limit clamped to 1..=100
/// with default 30, an unknown category silently clears (the HTTP layer
/// rejects it instead; both contracts are retained), search JS-trimmed
/// and cut to 100 UTF-16 units, cursor decoded by the native cursor codec.
pub fn normalize_page_query(
    input: &PageQueryInput<'_>,
) -> Result<NormalizedPageQuery, BusinessError> {
    let category = match input.category {
        Some(value @ ("work" | "calendar" | "mention" | "notice" | "system")) => {
            Some(value.to_owned())
        }
        _ => None,
    };
    let cursor = match input.cursor {
        None | Some("") => None,
        Some(value) => Some(InboxCursor::decode(value)?),
    };
    Ok(NormalizedPageQuery {
        all: input.view == Some("all"),
        category,
        search: utf16_window(js_trim(input.search.unwrap_or_default()), 100),
        cursor,
        limit: input.limit.unwrap_or(30).clamp(1, 100) as usize,
    })
}

#[derive(Clone, Debug)]
pub struct PageOutcome {
    pub accepted: Vec<CandidateVerdict>,
    /// Cursor of the last returned item; set only when `has_more`.
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Mirror of the TS refill loop over already-ordered candidates
/// (`ORDER BY delivered_at DESC, id DESC`): dropped rows never shorten
/// the page, the first item past `limit` decides `has_more`, and the
/// next cursor names the last returned item so same-timestamp neighbours
/// continue exactly where this page stopped.
pub fn qualify_page(
    candidates: &[CandidateFacts],
    proofs: &[ResolveProofs],
    limit: usize,
) -> Result<PageOutcome, BusinessError> {
    let limit = limit.clamp(1, 100);
    let mut accepted: Vec<CandidateVerdict> = Vec::new();
    let mut page_end: Option<InboxCursor> = None;
    let mut has_more = false;
    for (facts, proof) in candidates.iter().zip(proofs.iter()) {
        let verdict = qualify_candidate(facts, proof)?;
        if matches!(verdict, CandidateVerdict::Drop) {
            continue;
        }
        accepted.push(verdict);
        if accepted.len() == limit {
            page_end = Some(InboxCursor {
                at: facts.delivered_at,
                id: facts.id.clone(),
            });
        }
        if accepted.len() > limit {
            has_more = true;
            break;
        }
    }
    let next_cursor = if has_more {
        page_end.map(|cursor| cursor.encode())
    } else {
        None
    };
    Ok(PageOutcome {
        accepted: accepted.into_iter().take(limit).collect(),
        next_cursor,
        has_more,
    })
}

/// Requested delivery-state change; `None` leaves that stamp untouched,
/// mirroring the TS `state.read` / `state.archived` optionals.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StateRequest {
    pub read: Option<bool>,
    pub archived: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateOutcome {
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    /// Legacy deliveries also stamp the retained staff-notification row.
    pub legacy: bool,
}

/// Mirror of TS `changeInboxState` qualification: a missing candidate or
/// a dropped verdict is 404 `INBOX_ITEM_NOT_FOUND`; the legacy Field 503
/// propagates; marking read/archived keeps an existing stamp, otherwise
/// stamps `now`, and clearing nulls it.
pub fn qualify_state_change(
    candidate: Option<&CandidateFacts>,
    proofs: &ResolveProofs,
    state: &StateRequest,
    now: i64,
) -> Result<StateOutcome, BusinessError> {
    let Some(facts) = candidate else {
        return Err(not_found());
    };
    if matches!(qualify_candidate(facts, proofs)?, CandidateVerdict::Drop) {
        return Err(not_found());
    }
    let stamp = |requested: Option<bool>, current: Option<i64>| match requested {
        None => current,
        Some(true) => Some(current.unwrap_or(now)),
        Some(false) => None,
    };
    Ok(StateOutcome {
        read_at: stamp(state.read, facts.read_at),
        archived_at: stamp(state.archived, facts.archived_at),
        legacy: facts.event_id.starts_with("legacy:"),
    })
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INBOX_ITEM_NOT_FOUND",
        "This update is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::inbox_targets::retained_inbox_destination;
    use serde_json::json;

    fn assert_drop(verdict: CandidateVerdict) {
        assert!(matches!(verdict, CandidateVerdict::Drop), "{verdict:?}");
    }

    fn facts(source_type: &str) -> CandidateFacts {
        CandidateFacts {
            id: "delivery-1".into(),
            event_id: "event-1".into(),
            delivered_at: 1_700_000_000_000,
            read_at: None,
            archived_at: None,
            source_type: source_type.into(),
            source_id: "source-1".into(),
            source_version: 3,
            category: "work".into(),
            preview: "Preview".into(),
            native_field_item: None,
        }
    }

    fn visible() -> ResolveProofs {
        ResolveProofs {
            visible: Some((
                Some("/staff-tasks/source-1".into()),
                Some(json!({"kind": "staff_task", "id": "source-1", "version": 3})),
            )),
            ..ResolveProofs::default()
        }
    }

    #[test]
    fn native_item_passes_through_before_every_legacy_branch() {
        let mut row = facts("field_service_order");
        let native = json!({"id": "delivery-1", "sourceType": "field_service_order"});
        row.native_field_item = Some(native.clone());
        let CandidateVerdict::Native(passed) =
            qualify_candidate(&row, &ResolveProofs::default()).unwrap()
        else {
            panic!("native item must pass through")
        };
        assert_eq!(passed, native);
    }

    #[test]
    fn legacy_field_row_fails_closed_with_the_retained_503() {
        let err = qualify_candidate(&facts("field_service_order"), &visible()).unwrap_err();
        assert_eq!(err.kind, FailureKind::Unavailable);
        assert_eq!(err.code, "NATIVE_FIELD_INBOX_REQUIRED");
        assert_eq!(
            err.message,
            "This Field Inbox operation requires its native owner."
        );
    }

    #[test]
    fn notice_stands_or_falls_with_its_existence_proof() {
        let row = facts("notice");
        let shown = qualify_candidate(
            &row,
            &ResolveProofs {
                notice_exists: true,
                ..Default::default()
            },
        )
        .unwrap();
        let CandidateVerdict::Item(item) = shown else {
            panic!("notice must show")
        };
        assert_eq!(item.href, None);
        assert_eq!(item.source, None);
        assert_drop(qualify_candidate(&row, &ResolveProofs::default()).unwrap());
    }

    #[test]
    fn versioned_calendar_appointment_needs_presence_and_invitation() {
        let row = facts("calendar_appointment");
        let mut row = row;
        row.source_id = "appt/one two".into();
        let proofs = ResolveProofs {
            appointment: Some(("appt-db-id".into(), 7)),
            invited: true,
            ..Default::default()
        };
        let CandidateVerdict::Item(item) = qualify_candidate(&row, &proofs).unwrap() else {
            panic!("invited appointment must show")
        };
        assert_eq!(
            item.href.as_deref(),
            Some("/calendar?event=appointment:appt%2Fone%20two")
        );
        assert_eq!(
            item.source,
            Some(json!({
                "kind": "calendar_appointment",
                "id": "appt-db-id",
                "version": 7,
                "href": "/calendar?event=appointment:appt%2Fone%20two",
                "label": "Appointment",
            }))
        );
        let uninvited = ResolveProofs {
            invited: false,
            ..proofs.clone()
        };
        assert_drop(qualify_candidate(&row, &uninvited).unwrap());
        assert_drop(qualify_candidate(&row, &ResolveProofs::default()).unwrap());
    }

    #[test]
    fn calendar_removed_shows_bare_only_when_the_row_survives() {
        let row = facts("calendar_removed");
        let proofs = ResolveProofs {
            appointment: Some(("appt-1".into(), 2)),
            ..Default::default()
        };
        let CandidateVerdict::Item(item) = qualify_candidate(&row, &proofs).unwrap() else {
            panic!("surviving removed appointment must show")
        };
        assert_eq!(item.href, None);
        assert_eq!(item.source, None);
        assert_drop(qualify_candidate(&row, &ResolveProofs::default()).unwrap());
    }

    #[test]
    fn unknown_types_drop_before_the_visible_proof_is_read() {
        assert_drop(qualify_candidate(&facts("future_source"), &visible()).unwrap());
        assert_drop(qualify_candidate(&facts(""), &visible()).unwrap());
    }

    #[test]
    fn staff_rows_stand_or_fall_with_the_visible_verdict() {
        let row = facts("task");
        let CandidateVerdict::Item(item) = qualify_candidate(&row, &visible()).unwrap() else {
            panic!("visible staff row must show")
        };
        assert_eq!(item.href.as_deref(), Some("/staff-tasks/source-1"));
        assert_eq!(item.source_type, "task");
        assert_drop(qualify_candidate(&row, &ResolveProofs::default()).unwrap());
    }

    #[test]
    fn learning_assignment_without_owner_visible_proof_drops() {
        let row = facts("learning_assignment");
        assert_drop(qualify_candidate(&row, &ResolveProofs::default()).unwrap());
        let proofs = ResolveProofs {
            visible: Some((Some("/learning/source-1".into()), None)),
            ..ResolveProofs::default()
        };
        let CandidateVerdict::Item(item) = qualify_candidate(&row, &proofs).unwrap() else {
            panic!("owner-verdict learning row must show")
        };
        assert_eq!(item.href.as_deref(), Some("/learning/source-1"));
        assert_drop(
            qualify_candidate(&facts("learning_certificate"), &proofs).unwrap(),
        );
    }

    #[test]
    fn staff_row_without_a_destination_href_drops() {
        let bare = ResolveProofs {
            visible: Some((None, None)),
            ..ResolveProofs::default()
        };
        assert_drop(qualify_candidate(&facts("leave"), &bare).unwrap());
        assert_drop(qualify_candidate(&facts("task"), &bare).unwrap());
    }

    #[test]
    fn staff_list_mirrors_the_ts_domain_table_exactly() {
        assert_eq!(STAFF_NOTIFICATION_SOURCE_TYPES.len(), 55);
        for kind in STAFF_NOTIFICATION_SOURCE_TYPES {
            assert!(is_staff_notification_source_type(kind), "{kind}");
            assert!(
                retained_inbox_destination(kind, "source-1").is_some(),
                "retained destination missing for {kind}"
            );
        }
        for absent in [
            "notice",
            "calendar_appointment",
            "calendar_removed",
            "future",
            "",
        ] {
            assert!(!is_staff_notification_source_type(absent), "{absent:?}");
        }
    }

    fn page_row(id: &str, source_type: &str) -> CandidateFacts {
        CandidateFacts {
            id: id.into(),
            ..facts(source_type)
        }
    }

    #[test]
    fn page_refills_past_dropped_rows_and_cursors_same_timestamp_neighbours() {
        // Ordered (delivered_at DESC, id DESC); the middle row drops, so
        // the third row refills the page and the fourth proves hasMore.
        let rows = vec![
            page_row("d-3", "task"),
            page_row("d-2", "future_source"),
            page_row("d-1", "task"),
            page_row("d-0", "task"),
        ];
        let proofs = vec![visible(), visible(), visible(), visible()];
        let page = qualify_page(&rows, &proofs, 2).unwrap();
        assert!(page.has_more);
        let ids: Vec<&str> = page
            .accepted
            .iter()
            .map(|v| match v {
                CandidateVerdict::Item(item) => item.id.as_str(),
                other => panic!("unexpected verdict {other:?}"),
            })
            .collect();
        assert_eq!(ids, ["d-3", "d-1"]);
        let cursor = InboxCursor::decode(page.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(
            cursor,
            InboxCursor {
                at: 1_700_000_000_000,
                id: "d-1".into()
            }
        );
    }

    #[test]
    fn page_without_overflow_has_no_cursor() {
        let rows = vec![page_row("d-1", "task")];
        let page = qualify_page(&rows, &[visible()], 30).unwrap();
        assert!(!page.has_more);
        assert_eq!(page.next_cursor, None);
        assert_eq!(page.accepted.len(), 1);
    }

    #[test]
    fn page_legacy_field_row_fails_the_whole_read() {
        let rows = vec![
            page_row("d-2", "task"),
            page_row("d-1", "field_service_order"),
        ];
        let err = qualify_page(&rows, &[visible(), visible()], 30).unwrap_err();
        assert_eq!(err.code, "NATIVE_FIELD_INBOX_REQUIRED");
    }

    #[test]
    fn normalization_mirrors_the_ts_application_layer() {
        let plain = normalize_page_query(&PageQueryInput::default()).unwrap();
        assert_eq!(plain.limit, 30);
        assert_eq!(plain.category, None);
        assert_eq!(plain.search, "");
        assert_eq!(plain.all, false);

        let query = normalize_page_query(&PageQueryInput {
            view: Some("all"),
            category: Some("bogus"),
            search: Some("  needle  "),
            cursor: None,
            limit: Some(250),
        })
        .unwrap();
        assert!(query.all);
        assert_eq!(query.category, None);
        assert_eq!(query.search, "needle");
        assert_eq!(query.limit, 100);

        let clamped = normalize_page_query(&PageQueryInput {
            limit: Some(0),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(clamped.limit, 1);
        let valid = normalize_page_query(&PageQueryInput {
            category: Some("mention"),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(valid.category.as_deref(), Some("mention"));
        let err = normalize_page_query(&PageQueryInput {
            cursor: Some("not-base64"),
            ..Default::default()
        })
        .unwrap_err();
        assert_eq!(err.code, "INVALID_CURSOR");
    }

    #[test]
    fn state_change_qualifies_then_stamps_like_the_ts_reader() {
        let mut row = facts("notice");
        row.event_id = "legacy:notice-1".into();
        let proofs = ResolveProofs {
            notice_exists: true,
            ..Default::default()
        };
        let marked = qualify_state_change(
            Some(&row),
            &proofs,
            &StateRequest {
                read: Some(true),
                archived: Some(true),
            },
            42,
        )
        .unwrap();
        assert_eq!(
            marked,
            StateOutcome {
                read_at: Some(42),
                archived_at: Some(42),
                legacy: true
            }
        );

        // An existing stamp survives a repeat mark; clearing nulls it.
        row.read_at = Some(7);
        let kept = qualify_state_change(
            Some(&row),
            &proofs,
            &StateRequest {
                read: Some(true),
                archived: None,
            },
            42,
        )
        .unwrap();
        assert_eq!(kept.read_at, Some(7));
        let cleared = qualify_state_change(
            Some(&row),
            &proofs,
            &StateRequest {
                read: Some(false),
                archived: Some(false),
            },
            42,
        )
        .unwrap();
        assert_eq!(cleared.read_at, None);
        assert_eq!(cleared.archived_at, None);
    }

    #[test]
    fn state_change_missing_or_dropped_candidate_is_the_retained_404() {
        let err =
            qualify_state_change(None, &ResolveProofs::default(), &StateRequest::default(), 1)
                .unwrap_err();
        assert_eq!(err.kind, FailureKind::NotFound);
        assert_eq!(err.code, "INBOX_ITEM_NOT_FOUND");
        assert_eq!(err.message, "This update is unavailable.");

        let dropped = facts("notice");
        let err = qualify_state_change(
            Some(&dropped),
            &ResolveProofs::default(),
            &StateRequest::default(),
            1,
        )
        .unwrap_err();
        assert_eq!(err.code, "INBOX_ITEM_NOT_FOUND");

        let field = facts("field_service_order");
        let err = qualify_state_change(
            Some(&field),
            &ResolveProofs::default(),
            &StateRequest::default(),
            1,
        )
        .unwrap_err();
        assert_eq!(err.code, "NATIVE_FIELD_INBOX_REQUIRED");
    }
}
