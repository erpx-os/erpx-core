pub use crate::shared::{Row, View, billing_line_of, consumption_line_of, epoch_at, error_line, fresh_or_none, history_line_of, job_reload, line_of, milli_label, minor_label, part_line_of, retryable, scope_key, selection_current, stamp, stamp_at, view};
pub use crate::home::{ServiceHome, ServiceSettingsScreen};
pub use crate::jobs::{BillingReleaseDraft, BillingReleaseHandlers, CancelDraft, CancelHandlers, CompleteDraft, CompleteSubmit, CompletionHandlers, DispatchHandlers, JobList, JobRecord, JobRecordSection, RecordLink, ResumeDraft, ResumeHandlers, VisitDraft, VisitExceptionDraft, VisitExceptionHandlers, VisitSubmit, actions_for, billing_release_draft_ok, billing_release_open, billing_release_replay_held, cancel_draft_ok, cancel_open, cancel_replay_held, complete_replay_held, complete_submit_of, completion_draft_ok, completion_draft_survives_reload, completion_open, customer_timeline_href, dispatch_at_invalid, dispatch_readback_line, dispatch_reason_invalid, draft_ok, filter_jobs, job_record_section_or_default, job_record_section_supported, job_row, job_rows, job_title, labor_minutes_of, queue_counts, queue_label, record_link_of, resume_draft_ok, resume_open, resume_replay_held, visit_exception_draft_ok, visit_exception_open, visit_exception_replay_held, visit_replay_held, visit_submit_of, work_order_draft_survives_reload};
pub use crate::agreements::{AgreementDraft, AgreementHandlers, AgreementReviewDraft, AgreementScreen, CustomerDraft, CustomerHandlers, CustomerPreparationScreen, OrderCreateScreen, OrderDraft, OrderHandlers, RequestDraft, RequestHandlers, RequestScreen, agreement_actions, agreement_assets, agreement_branches, agreement_create_open, agreement_currency_of, agreement_departments, agreement_draft_ok, agreement_minor_of, agreement_replay_held, agreement_review_draft_ok, agreement_review_open, agreement_review_replay_held, agreement_row, agreement_workspace_stale, customer_create_open, customer_draft_ok, customer_replay_held, customer_terms_of, customer_unavailable_text, order_agreements_for, order_asset_of, order_assets_for, order_create_open, order_draft_ok, order_replay_held, request_draft_ok, request_open, request_replay_held, request_scheduled_of, warranty_bps_of};
pub use crate::parts::{ExistingDraft, PARTS_ROLES, PartsHandlers, PartsPrerequisitesScreen, PartsSetupScreen, PrereqAccountDraft, PrereqChartDraft, PrereqHandlers, PrereqPeriodDraft, PrereqRateDraft, SetupDraft, account_choices, existing_draft_ok, parts_account_label, parts_configure_open, parts_confirm_open, parts_draft_ok, parts_existing_pending, parts_replay_held, parts_unavailable_text, prereq_account_is_control, prereq_account_ok, prereq_account_open, prereq_account_replay_held, prereq_account_row, prereq_chart_ok, prereq_chart_open, prereq_chart_replay_held, prereq_chart_row, prereq_period_ok, prereq_period_open, prereq_period_replay_held, prereq_period_row, prereq_rate_ok, prereq_rate_open, prereq_rate_replay_held, prereq_rate_row, prereq_replay_locks, prereq_unavailable_text, settings_read_only};
pub use crate::initial::{InitialAssignDraft, InitialCountHandlers, InitialCountRecordScreen, InitialCountScreen, InitialDecisionDraft, InitialPrepareDraft, InitialUpdateDraft, StockMasterFields, StockProductDraft, StockWarehouseDraft, initial_action_ok, initial_actions, initial_allocation_ok, initial_assign_ok, initial_assign_open, initial_assign_replay_held, initial_attachment_ids, initial_decision_replay_held, initial_lot_total, initial_notice_text, initial_prepare_ok, initial_prepare_open, initial_prepare_replay_held, initial_selection_reviewed, initial_unavailable_text, initial_update_ok, initial_update_open, initial_update_replay_held, stock_branch_preparation_needed, stock_product_draft_ok, stock_product_open, stock_product_replay_held, stock_tax_of, stock_warehouse_draft_ok, stock_warehouse_open, stock_warehouse_replay_held};
pub use crate::issue::{IssueChoice, IssueDraft, IssueLot, IssuePanel, ReserveDraft, ReserveHandlers, SpareChoice, issue_allocations, issue_choices, issue_draft_ok, issue_lot_quantities_of, issue_lots, issue_open, issue_replay_held, quantity_milli_of, reserve_draft_ok, reserve_open, reserve_replay_held, spare_choices};
pub use crate::visits::{VisitAddDraft, VisitBindDraft, VisitFilesPanel, VisitWithdrawDraft, visit_add_open, visit_add_replay_held, visit_bind_open, visit_bind_replay_held, visit_caption_ok, visit_current_set, visit_file_download_ok, visit_history_sets, visit_link_row, visit_link_state_text, visit_purpose_change_locked, visit_purpose_of, visit_size_text, visit_withdraw_ok, visit_withdraw_replay_held};
pub use crate::exceptions::{CardDraft, CardHandlers, CollaborationList, ExceptionDraft, ExceptionHandlers, ExceptionList, ExceptionRecord, LinkDraft, LinkHandlers, NewCardDraft, NewCardHandlers, OpenDraft, OpenHandlers, SupportRecord, UnlinkDraft, UnlinkHandlers, card_actions, card_draft_ok, card_owner_label, card_replay_held, card_row, card_source_href, exception_actions, exception_actions_for, exception_draft_ok, exception_replay_held, exception_row, exception_rows, exception_summary, exception_summary_line, exception_title, link_draft_ok, link_replay_held, new_card_draft_ok, new_card_replay_held, open_draft_ok, open_receipt_matches, open_replay_held, relation_row, support_managed_text, support_title, unlink_draft_ok, unlink_replay_held};
pub use crate::inbox::{InboxDraft, InboxList, inbox_actions, inbox_draft_ok, inbox_receipt_matches, inbox_replay_held, inbox_row, inbox_rows};
pub use crate::executive::{ExecutiveEvidenceOpenDraft, ExecutiveEvidenceScreen, ExecutiveEvidenceSearchDraft, ExecutiveScreen, executive_breakdown_of, executive_day_millis, executive_evidence_item_row, executive_evidence_open_draft, executive_evidence_open_ok, executive_evidence_open_want, executive_evidence_query_of, executive_evidence_record_row, executive_evidence_row, executive_evidence_search_draft, executive_metric_of, executive_next_cursor, executive_query_of, executive_row, executive_source_row};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use dioxus::prelude::*;
    use crate::port::{Agreement, AgreementAsset, AgreementReviewAction, Card, CardAct, DispatchAction, DispatchRoster, Exception, ExceptionAction, ExceptionDetail, ExceptionPage, ExecutiveBreakdown, ExecutiveEvidenceItem, ExecutiveEvidenceRecord, ExecutiveEvidenceRow, ExecutiveMetric, ExecutiveRow, ExecutiveSource, InboxAct, InboxItem, InboxReceipt, InitialCountAction, InitialCountRecord, InitialCountWorkspace, Job, JobDetail, JobPage, OpenContext, OrderCreateSource, PartsAccount, PartsMapping, PartsPrerequisites, PartsSetup, Person, PrereqPeriod, PrereqRate, Relation, ServiceError, ServicePort, Support, SupportDetail, TicketReference, UploadFile, VisitFilesPage, VisitLink, VisitPurpose, VisitSet};
    use crate::shared::SvcPort;
    use crate::home::{home_failed, home_queue};
    use crate::parts::{PartsWant, PrereqWant};
    use crate::issue::{intent_key};
    use serde_json::json;

    fn job(id: &str, status: &str) -> Job {
        Job {
            id: id.to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            status: status.to_owned(),
            technician: "tech1".to_owned(),
            scheduled_at: Some(1_700_003_600_000),
            version: 3,
            exception_reason: String::new(),
            can_work: true,
            can_release_billing: false,
        }
    }

    #[test]
    fn stale_selection_completion_rejected_for_data_and_error() {
        let started = Some("job-a".to_owned());
        let newer = Some("job-b".to_owned());
        assert!(selection_current(&started, &started.clone()));
        assert!(!selection_current(&started, &newer));
        let data: Result<Option<String>, ServiceError> = Ok(Some("prior".to_owned()));
        assert!(matches!(
            fresh_or_none(true, data.clone()),
            Ok(Some(value)) if value == "prior"
        ));
        assert!(matches!(fresh_or_none(false, data), Ok(None)));
        let failure: Result<Option<String>, ServiceError> =
            Err(ServiceError::Unavailable("prior".to_owned()));
        assert!(matches!(
            fresh_or_none(true, failure.clone()),
            Err(ServiceError::Unavailable(message)) if message == "prior"
        ));
        assert!(matches!(fresh_or_none(false, failure), Ok(None)));
        let review_started = Some((
            "w1".to_owned(),
            "p1".to_owned(),
            "2026-01-01".to_owned(),
        ));
        assert!(selection_current(&review_started, &review_started.clone()));
        assert!(!selection_current(&review_started, &None));
        assert!(selection_current(
            &VisitPurpose::SitePhoto,
            &VisitPurpose::SitePhoto
        ));
        assert!(!selection_current(
            &VisitPurpose::SitePhoto,
            &VisitPurpose::TechnicianReport
        ));
        let source = concat!(include_str!("jobs.rs"), include_str!("initial.rs"), include_str!("visits.rs"), include_str!("exceptions.rs"), include_str!("executive.rs"));
        assert!(source.contains(
            "fresh_or_none(selection_current(&want, &*picked.read()), result)"
        ));
        assert!(source.contains(
            "fresh_or_none(selection_current(&want, &*submitted.read()), result)"
        ));
        assert!(source.contains("selection_current(&(Some(base.clone()), pages), &now)"));
        assert!(source.contains("selection_current(&started, &now)"));
        assert!(source.contains("if selection_current(&started, &*purpose.read())"));
        assert!(source.contains("if selection_current(&picked, &*review.read())"));
        assert!(source.contains(
            "fresh_or_none(selection_current(&want, &*open_draft.read()), result)"
        ));
    }

    #[test]
    fn actions_follow_status() {
        assert_eq!(
            actions_for(&job("j1", "open")),
            vec![DispatchAction::Schedule]
        );
        assert_eq!(
            actions_for(&job("j1", "scheduled")),
            vec![DispatchAction::Schedule, DispatchAction::Dispatch]
        );
        assert_eq!(
            actions_for(&job("j1", "dispatched")),
            vec![DispatchAction::Start]
        );
        assert!(actions_for(&job("j1", "in_visit")).is_empty());
        assert!(actions_for(&job("j1", "completed")).is_empty());
    }

    #[test]
    fn queue_counts_split_statuses() {
        let page = JobPage {
            items: vec![
                job("a", "open"),
                job("b", "scheduled"),
                job("c", "scheduled"),
                job("d", "dispatched"),
                job("e", "completed"),
            ],
        };
        assert_eq!(queue_counts(&page), (1, 2, 1));
    }

    #[test]
    fn detail_lines_format_real_amounts_and_reject_partial_rows() {
        assert_eq!(
            part_line_of(&json!({
                "sku": "VLV-1", "quantity_milli": 2000, "consumed_milli": 500, "released_milli": 250
            }))
            .as_deref(),
            Some("VLV-1 · reserved 2 · issued 0.5 · released 0.25")
        );
        assert_eq!(
            consumption_line_of(&json!({
                "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB",
                "value_minor": 1250, "journal_status": "posted", "journal_id": "jrnl-1"
            }))
            .as_deref(),
            Some("Gasket · 2 · THB 12.50 · posted")
        );
        assert_eq!(
            history_line_of(&json!({"version": 3, "action": "schedule", "reason": "Booked"}))
                .as_deref(),
            Some("Version 3 · schedule · Booked")
        );
        assert_eq!(
            billing_line_of(&json!({
                "currency": "THB", "amount_minor": 1500, "status": "released", "invoice_id": "inv-1"
            }))
            .as_deref(),
            Some("THB 15.00 · released")
        );
        assert_eq!(part_line_of(&json!({"sku": "VLV-1"})), None);
        assert_eq!(consumption_line_of(&json!({"id": "cons1", "invoice_id": "inv1"})), None);
        assert_eq!(history_line_of(&json!({"id": "hist1", "action": "schedule", "version": 2})), None);
        assert_eq!(billing_line_of(&json!({"id": "bill1", "status": "open"})), None);
    }

    #[test]
    fn filter_jobs_matches_queue_and_text() {
        let mut other = job("c", "completed");
        other.issue = "Pump leak".to_owned();
        let page = JobPage {
            items: vec![job("a", "open"), job("b", "scheduled"), other],
        };
        assert_eq!(filter_jobs(&page, "scheduled", "").len(), 1);
        assert_eq!(filter_jobs(&page, "other", "").len(), 1);
        assert_eq!(filter_jobs(&page, "all", "pump").len(), 1);
        assert_eq!(filter_jobs(&page, "all", "TECH1").len(), 3);
        assert!(filter_jobs(&page, "open", "pump").is_empty());
    }

    #[test]
    fn epoch_and_stamp_round_trip_utc() {
        assert_eq!(epoch_at("2023-11-14T22:00:00"), Some(1_699_999_200_000));
        assert_eq!(stamp_at(&Some(1_699_999_200_000)), "2023-11-14T22:00:00");
        assert_eq!(
            epoch_at(&stamp_at(&Some(1_700_003_600_000))),
            Some(1_700_003_600_000)
        );
        assert_eq!(stamp_at(&None), "");
        assert_eq!(stamp_at(&Some(0)), "");
    }

    #[test]
    fn epoch_rejects_invalid_dates() {
        assert_eq!(epoch_at("2023-02-29T10:00:00"), None);
        assert_eq!(epoch_at("2024-02-29T10:00:00"), Some(1_709_200_800_000));
        assert_eq!(epoch_at("2024-13-01T10:00:00"), None);
        assert_eq!(epoch_at("2024-01-01T24:00:00"), None);
        assert_eq!(epoch_at("not-a-date"), None);
        assert_eq!(epoch_at(""), None);
    }

    #[test]
    fn draft_ok_mirrors_wire_rules() {
        assert!(draft_ok(
            DispatchAction::Schedule,
            "tech1",
            "2024-03-01T09:00:00",
            "Book it"
        ));
        assert!(!draft_ok(
            DispatchAction::Schedule,
            "",
            "2024-03-01T09:00:00",
            "Book it"
        ));
        assert!(!draft_ok(DispatchAction::Schedule, "tech1", "", "Book it"));
        assert!(!draft_ok(DispatchAction::Dispatch, "", "", "no"));
        assert!(draft_ok(DispatchAction::Dispatch, "", "", "Ready now"));
        assert!(draft_ok(DispatchAction::Start, "", "", "Begin work"));
    }

    #[test]
    fn dispatch_field_invalid_only_when_entered_value_is_wrong() {
        assert!(!dispatch_at_invalid(""));
        assert!(!dispatch_at_invalid("   "));
        assert!(!dispatch_at_invalid("2024-03-01T09:00:00"));
        assert!(dispatch_at_invalid("2024-13-01T09:00:00"));
        assert!(dispatch_at_invalid("not-a-date"));
        assert!(!dispatch_reason_invalid(""));
        assert!(!dispatch_reason_invalid("   "));
        assert!(!dispatch_reason_invalid("Book it"));
        assert!(dispatch_reason_invalid("no"));
        assert!(dispatch_reason_invalid(&"x".repeat(3001)));
    }

    #[test]
    fn dispatch_readback_line_confirms_saved_assignment() {
        let mut done = job("j1", "scheduled");
        done.version = 4;
        assert_eq!(
            dispatch_readback_line(&done),
            "scheduled · Technician tech1 · Scheduled 2023-11-14T23:13:20 · version 4"
        );
        done.technician = String::new();
        done.scheduled_at = None;
        assert_eq!(
            dispatch_readback_line(&done),
            "scheduled · Technician — · Scheduled — · version 4"
        );
    }

    #[test]
    fn line_of_prefers_named_scalars() {
        let row = json!({"sku": "S1", "product_name": "Valve", "available_milli": 42, "warehouse_name": "Main"});
        assert_eq!(line_of(&row), "Valve · S1 · 42");
        assert_eq!(line_of(&json!({"id": "x1"})), "x1");
        assert_eq!(line_of(&json!([1, 2])), "—");
        assert_eq!(line_of(&json!({})), "—");
    }

    fn exc(status: &str) -> Exception {
        Exception {
            id: "e1".to_owned(),
            title: "Missed visit".to_owned(),
            issue: "No answer".to_owned(),
            status: status.to_owned(),
            priority: "high".to_owned(),
            area: "field".to_owned(),
            source_id: "job1".to_owned(),
            version: 3,
            resolved_by: None,
        }
    }

    #[test]
    fn exception_actions_follow_status_and_review() {
        assert_eq!(
            exception_actions("open", false),
            vec![ExceptionAction::Acknowledge, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("open", true),
            vec![
                ExceptionAction::Acknowledge,
                ExceptionAction::Assign,
                ExceptionAction::Prioritize,
                ExceptionAction::Escalate,
                ExceptionAction::Cancel,
            ]
        );
        assert_eq!(
            exception_actions("acknowledged", false),
            vec![ExceptionAction::Start, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("in_progress", false),
            vec![ExceptionAction::Resolve, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("awaiting_review", true),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert!(exception_actions("awaiting_review", false).is_empty());
        assert_eq!(
            exception_actions("resolved", true),
            vec![ExceptionAction::Close]
        );
        assert_eq!(
            exception_actions("closed", true),
            vec![ExceptionAction::Reopen]
        );
        assert!(exception_actions("cancelled", true).is_empty());
        assert_eq!(exc("open").status, "open");
    }

    #[test]
    fn exception_actions_for_owner_and_independent_review() {
        assert_eq!(
            exception_actions_for("open", false, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Acknowledge, ExceptionAction::Escalate]
        );
        assert!(
            exception_actions_for("open", false, Some("user2"), Some("user1"), None).is_empty()
        );
        assert_eq!(
            exception_actions_for(
                "awaiting_review",
                true,
                Some("user2"),
                Some("user1"),
                Some("user3")
            ),
            vec![
                ExceptionAction::Approve,
                ExceptionAction::Reject,
                ExceptionAction::Assign,
                ExceptionAction::Cancel
            ]
        );
        assert_eq!(
            exception_actions_for("awaiting_review", true, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert_eq!(
            exception_actions_for(
                "awaiting_review",
                true,
                Some("user2"),
                Some("user1"),
                Some("user2")
            ),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert_eq!(
            exception_actions_for("resolved", true, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Close]
        );
        assert!(
            exception_actions_for("resolved", true, Some("user2"), Some("user1"), None).is_empty()
        );
        assert_eq!(
            exception_actions_for("open", true, Some("user2"), Some("user1"), None),
            vec![
                ExceptionAction::Assign,
                ExceptionAction::Prioritize,
                ExceptionAction::Cancel
            ]
        );
    }

    #[test]
    fn exception_actions_fail_closed_when_actor_unknown() {
        assert!(exception_actions_for("open", false, None, Some("user1"), None).is_empty());
        assert!(exception_actions_for("open", false, Some(""), Some("user1"), None).is_empty());
        assert!(exception_actions_for("acknowledged", false, None, Some("user1"), None).is_empty());
        assert!(
            exception_actions_for("awaiting_review", true, None, Some("user1"), Some("user3"))
                .is_empty()
        );
        assert!(exception_actions_for("resolved", true, None, Some("user1"), None).is_empty());
        assert!(exception_actions_for("closed", true, None, Some("user1"), None).is_empty());
    }

    #[test]
    fn exception_review_requires_proven_independence() {
        let unknown_owner =
            exception_actions_for("awaiting_review", true, Some("user2"), None, Some("user3"));
        assert!(!unknown_owner.contains(&ExceptionAction::Approve));
        assert!(!unknown_owner.contains(&ExceptionAction::Reject));
        assert!(unknown_owner.contains(&ExceptionAction::Assign));
        let unknown_resolver =
            exception_actions_for("awaiting_review", true, Some("user2"), Some("user1"), None);
        assert!(!unknown_resolver.contains(&ExceptionAction::Approve));
        assert!(!unknown_resolver.contains(&ExceptionAction::Reject));
        assert!(unknown_resolver.contains(&ExceptionAction::Cancel));
        let proven = exception_actions_for(
            "awaiting_review",
            true,
            Some("user2"),
            Some("user1"),
            Some("user3"),
        );
        assert!(proven.contains(&ExceptionAction::Approve));
        assert!(proven.contains(&ExceptionAction::Reject));
    }

    #[test]
    fn intent_key_mints_fresh_hex_nonce() {
        let first = intent_key().expect("intent key");
        let second = intent_key().expect("intent key");
        assert_eq!(first.len(), 32);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn stamp_formats_utc_datetime() {
        assert_eq!(stamp(&Some(1_700_003_600_000)), "2023-11-14T23:13:20");
        assert_eq!(stamp(&None), "—");
        assert_eq!(stamp(&Some(0)), "—");
    }

    #[test]
    fn exception_draft_ok_mirrors_decode() {
        assert!(exception_draft_ok(
            ExceptionAction::Assign,
            "user2",
            "",
            "",
            "Taking this one"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Assign,
            "",
            "",
            "",
            "Taking this one"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Escalate,
            "user9",
            "",
            "",
            "Needs backup"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Resolve,
            "",
            "no",
            "",
            "Work finished"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Resolve,
            "",
            "Site fixed",
            "",
            "Work finished"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Prioritize,
            "",
            "",
            "critical",
            "Raise it now"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Prioritize,
            "",
            "",
            "urgent",
            "Raise it now"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Acknowledge,
            "",
            "",
            "",
            "no"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Acknowledge,
            "",
            "",
            "",
            "Seen now"
        ));
    }

    #[test]
    fn completion_open_only_in_visit() {
        assert!(completion_open(&job("j1", "in_visit")));
        assert!(!completion_open(&job("j1", "dispatched")));
        assert!(!completion_open(&job("j1", "completed")));
        assert!(!completion_open(&job("j1", "open")));
    }

    #[test]
    fn completion_draft_ok_mirrors_wire_rules() {
        assert!(completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(completion_draft_ok(
            "0",
            "Evidence noted",
            "Confirmed on site",
            "No labor booked"
        ));
        assert!(!completion_draft_ok(
            "",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "-1",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "1.5",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "no",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "no",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "no"
        ));
        assert_eq!(labor_minutes_of(" 45 "), Some(45));
        assert_eq!(
            labor_minutes_of("9007199254740991"),
            Some(9_007_199_254_740_991)
        );
        assert_eq!(labor_minutes_of("9007199254740992"), None);
        assert_eq!(labor_minutes_of("abc"), None);
    }

    #[test]
    fn create_replay_held_predicates_match_scope_and_retryable() {
        let err = ServiceError::Unavailable("lost response".to_owned());
        let order = OrderDraft {
            ticket_id: "t1".to_owned(),
            ticket_version: 2,
            customer_id: "c1".to_owned(),
            agreement_id: "a1".to_owned(),
            agreement_version: 3,
            asset_id: None,
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            technician_id: "tech1".to_owned(),
            scheduled_at: None,
            key: "k1".to_owned(),
        };
        assert!(order_replay_held(Some(&order), "t1", Some(&err)));
        assert!(!order_replay_held(Some(&order), "t2", Some(&err)));
        assert!(!order_replay_held(None, "t1", Some(&err)));
        assert!(!order_replay_held(
            Some(&order),
            "t1",
            Some(&ServiceError::Forbidden)
        ));
        assert!(!order_replay_held(Some(&order), "t1", None));
        let request = RequestDraft {
            agreement_id: "a1".to_owned(),
            agreement_version: 3,
            title: "Repair".to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            technician_id: "tech1".to_owned(),
            scheduled_at: None,
            key: "k2".to_owned(),
        };
        assert!(request_replay_held(Some(&request), "a1", Some(&err)));
        assert!(!request_replay_held(Some(&request), "a2", Some(&err)));
        let customer = CustomerDraft {
            expected_version: 0,
            context_key: "ctx1".to_owned(),
            code: "CUST-1".to_owned(),
            name: "New Co".to_owned(),
            currency: "THB".to_owned(),
            tax_registration: None,
            payment_terms_days: 30,
            credit_limit: "0".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(customer_replay_held(Some(&customer), "ctx1", Some(&err)));
        assert!(!customer_replay_held(Some(&customer), "ctx2", Some(&err)));
        let agreement = AgreementDraft {
            branch_id: "br1".to_owned(),
            department_id: None,
            customer_id: "c1".to_owned(),
            asset_id: None,
            title: "Annual cover".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            currency: "THB".to_owned(),
            visit_rate_minor: 100,
            warranty_discount_bps: 0,
            key: "k4".to_owned(),
        };
        assert!(agreement_replay_held(Some(&agreement), "c1", Some(&err)));
        assert!(!agreement_replay_held(Some(&agreement), "c2", Some(&err)));
        let prepare = InitialPrepareDraft {
            expected_version: 0,
            context_key: "ctx1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            counted_quantity: "12.500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            allocations: Vec::new(),
            key: "k5".to_owned(),
        };
        assert!(initial_prepare_replay_held(
            Some(&prepare),
            "wh1",
            "p1",
            "2026-01-15",
            Some(&err)
        ));
        assert!(!initial_prepare_replay_held(
            Some(&prepare),
            "wh1",
            "p1",
            "2026-01-16",
            Some(&err)
        ));
        let warehouse = StockWarehouseDraft {
            code: "MAIN".to_owned(),
            name: "Main".to_owned(),
            branch_id: "br1".to_owned(),
            key: "k6".to_owned(),
        };
        assert!(stock_warehouse_replay_held(
            Some(&warehouse),
            "br1",
            Some(&err)
        ));
        assert!(!stock_warehouse_replay_held(
            Some(&warehouse),
            "br2",
            Some(&err)
        ));
        let product = StockProductDraft {
            sku: "VLV-1".to_owned(),
            name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            price: "10.00".to_owned(),
            tax_bps: 0,
            key: "k7".to_owned(),
        };
        assert!(stock_product_replay_held(
            Some(&product),
            " VLV-1 ",
            Some(&err)
        ));
        assert!(!stock_product_replay_held(
            Some(&product),
            "VLV-2",
            Some(&err)
        ));
        let link = LinkDraft {
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            target_type: "support_ticket".to_owned(),
            target_id: "t1".to_owned(),
            relation: "related".to_owned(),
            reason: "Same fault".to_owned(),
            key: "k8".to_owned(),
        };
        assert!(link_replay_held(Some(&link), Some(&err)));
        assert!(!link_replay_held(None, Some(&err)));
        let card = NewCardDraft {
            source_id: "job1".to_owned(),
            title: "Call site".to_owned(),
            owner_id: "user1".to_owned(),
            due_at: 1_700_003_600_000,
            reason: "Follow up".to_owned(),
            key: "k9".to_owned(),
        };
        assert!(new_card_replay_held(Some(&card), Some(&err)));
        assert!(!new_card_replay_held(
            Some(&card),
            Some(&ServiceError::Forbidden)
        ));
    }

    #[test]
    fn initial_attachment_ids_dedupe_and_action_rejects_duplicates() {
        assert_eq!(
            initial_attachment_ids(" set-1, set-2, set-1 ,, set-2 "),
            vec!["set-1".to_owned(), "set-2".to_owned()]
        );
        let record = crate::port::InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "12.500".to_owned(),
            counted_value: "12500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        };
        assert!(initial_action_ok(
            &record,
            crate::port::InitialCountAction::Submit,
            "",
            &["set-1".to_owned(), "set-2".to_owned()]
        ));
        assert!(!initial_action_ok(
            &record,
            crate::port::InitialCountAction::Submit,
            "",
            &["set-1".to_owned(), " set-1 ".to_owned()]
        ));
    }

    #[test]
    fn initial_update_gates_match_server_preparer_rules() {
        let record = crate::port::InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 2,
            count_date: "2026-01-15".to_owned(),
            reason: "First count evidence".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "3.500".to_owned(),
            counted_value: "35.00".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        };
        assert!(initial_update_open(&record));
        assert!(initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.250",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-02-30",
            "Corrected count evidence",
            "4.25",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "four",
            "4.25",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.2345",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.25",
            "",
            &[]
        ));
        let allocation = crate::port::InitialCountAllocation {
            lot_id: None,
            lot_code: Some("Lot A".to_owned()),
            serial_number: None,
            manufactured_date: None,
            expiry_date: None,
            counted_quantity: "4.250".to_owned(),
            unit_cost: Some("10.00".to_owned()),
        };
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.25",
            "10.00",
            &[allocation.clone()]
        ));

        let mut rejected = record.clone();
        rejected.status = "rejected".to_owned();
        assert!(initial_update_open(&rejected));

        let mut submitted = record.clone();
        submitted.status = "submitted".to_owned();
        assert!(!initial_update_open(&submitted));
        assert!(!initial_update_ok(
            &submitted,
            "2026-01-16",
            "Corrected count evidence",
            "4.25",
            "10.00",
            &[]
        ));

        let mut not_preparer = record.clone();
        not_preparer.can_submit = false;
        assert!(!initial_update_open(&not_preparer));

        let mut lot_record = record.clone();
        lot_record.tracking_mode = "lot".to_owned();
        assert!(initial_update_ok(
            &lot_record,
            "2026-01-16",
            "Corrected count evidence",
            "4.250",
            "",
            &[allocation.clone()]
        ));
        assert!(!initial_update_ok(
            &lot_record,
            "2026-01-16",
            "Corrected count evidence",
            "5.000",
            "",
            &[allocation.clone()]
        ));
        let mut no_cost = allocation.clone();
        no_cost.unit_cost = None;
        assert!(!initial_update_ok(
            &lot_record,
            "2026-01-16",
            "Corrected count evidence",
            "4.250",
            "",
            &[no_cost]
        ));

        let draft = InitialUpdateDraft {
            id: "count-1".to_owned(),
            expected_version: 2,
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            count_date: "2026-01-16".to_owned(),
            reason: "Corrected count evidence".to_owned(),
            counted_quantity: "4.25".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            allocations: Vec::new(),
            key: "k1".to_owned(),
        };
        let err = ServiceError::Unavailable("saved but unconfirmed".to_owned());
        assert!(initial_update_replay_held(Some(&draft), "count-1", Some(&err)));
        assert!(!initial_update_replay_held(
            Some(&draft),
            "count-2",
            Some(&err)
        ));
        assert!(!initial_update_replay_held(
            Some(&draft),
            "count-1",
            Some(&ServiceError::Forbidden)
        ));
        assert!(!initial_update_replay_held(None, "count-1", Some(&err)));
    }

    #[test]
    fn customer_and_agreement_draft_ok_require_permission_flags() {
        let prep = crate::port::CustomerPreparation {
            company_id: "co1".to_owned(),
            available: true,
            context_key: Some("ctx1".to_owned()),
            can_create: true,
            currencies: vec![crate::port::CustomerCurrency {
                code: "THB".to_owned(),
                name: "Thai baht".to_owned(),
            }],
            customers: Vec::new(),
            unavailable_reason: None,
        };
        assert!(customer_draft_ok(&prep, "CUST-9", "New Co", "THB", "", "30", "0"));
        let mut denied = prep.clone();
        denied.can_create = false;
        assert!(!customer_draft_ok(
            &denied, "CUST-9", "New Co", "THB", "", "30", "0"
        ));
        let mut unavailable = prep.clone();
        unavailable.available = false;
        unavailable.context_key = None;
        assert!(!customer_draft_ok(
            &unavailable, "CUST-9", "New Co", "THB", "", "30", "0"
        ));
        let workspace = crate::port::AgreementWorkspace {
            workspace_key: "wk1".to_owned(),
            can_create_agreement: true,
            can_use_asset_references: false,
            scope_branch_id: Some("br1".to_owned()),
            scope_department_id: None,
            agreements: Vec::new(),
            customers: vec![crate::port::CustomerReference {
                id: "party-1".to_owned(),
                code: String::new(),
                name: "Existing Co".to_owned(),
                currency: "THB".to_owned(),
            }],
            nodes: vec![crate::port::AgreementNode {
                id: "br1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Bangkok".to_owned(),
                branch_id: "br1".to_owned(),
            }],
            assets: Vec::new(),
        };
        assert!(agreement_draft_ok(
            &workspace,
            "br1",
            "",
            "party-1",
            "",
            "Annual cover",
            "2026-01-01",
            "2026-12-31",
            "1500.00",
            "5"
        ));
        let mut denied_workspace = workspace.clone();
        denied_workspace.can_create_agreement = false;
        assert!(!agreement_draft_ok(
            &denied_workspace,
            "br1",
            "",
            "party-1",
            "",
            "Annual cover",
            "2026-01-01",
            "2026-12-31",
            "1500.00",
            "5"
        ));
        assert!(!retryable(&ServiceError::Forbidden));
        assert!(retryable(&ServiceError::Unauthorized));
    }

    #[test]
    fn job_reload_only_on_denied_or_conflict() {
        assert!(job_reload(&ServiceError::Forbidden));
        assert!(job_reload(&ServiceError::Conflict("stale".into(), None)));
        assert!(!job_reload(&ServiceError::Unauthorized));
        assert!(!job_reload(&ServiceError::Unavailable("lost".into())));
        assert!(!job_reload(&ServiceError::NotFound));
        assert!(!job_reload(&ServiceError::Invalid("bad".into())));
    }

    #[test]
    fn completion_draft_survives_reload_after_failed_close() {
        assert!(completion_draft_survives_reload(&ServiceError::Forbidden));
        assert!(completion_draft_survives_reload(&ServiceError::Conflict(
            "stale".into(),
            None
        )));
        assert!(completion_draft_survives_reload(&ServiceError::Unavailable(
            "saved but unread".into()
        )));
        assert!(completion_draft_survives_reload(&ServiceError::Unauthorized));
        assert!(!completion_draft_survives_reload(&ServiceError::NotFound));
        assert!(!completion_draft_survives_reload(&ServiceError::Invalid(
            "bad".into()
        )));
    }

    #[test]
    fn work_order_draft_survives_reload_only_same_record_after_survivable_error() {
        let conflict = ServiceError::Conflict("stale".into(), None);
        let resume = ResumeDraft {
            id: "j1".to_owned(),
            expected_version: 3,
            reason: "Access restored".to_owned(),
            key: "k1".to_owned(),
        };
        let open = OpenDraft {
            job_id: "j1".to_owned(),
            source_version: 3,
            policy_id: "pol1".to_owned(),
            policy_version: 1,
            title: "Gate locked".to_owned(),
            issue: "No access to plant room".to_owned(),
            priority: "normal".to_owned(),
            owner_id: "user1".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(work_order_draft_survives_reload(
            Some(&conflict),
            Some(resume.id.as_str()),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&conflict),
            Some(open.job_id.as_str()),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&ServiceError::Forbidden),
            Some("j1"),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&ServiceError::Unavailable("lost".into())),
            Some("j1"),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&ServiceError::Unauthorized),
            Some("j1"),
            "j1"
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&conflict),
            Some("j1"),
            "j2"
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&conflict),
            Some("j1"),
            ""
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&conflict),
            None,
            "j1"
        ));
        assert!(!work_order_draft_survives_reload(None, Some("j1"), "j1"));
        assert!(!work_order_draft_survives_reload(
            Some(&ServiceError::NotFound),
            Some("j1"),
            "j1"
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&ServiceError::Invalid("bad".into())),
            Some("j1"),
            "j1"
        ));
    }

    #[test]
    fn agreement_workspace_stale_invalidates_replay_but_generic_loss_preserves_it() {
        let stale = ServiceError::Unavailable("malformed agreement workspace".to_owned());
        assert!(agreement_workspace_stale(&stale));
        assert!(!agreement_workspace_stale(&ServiceError::Unavailable(
            "lost response".to_owned()
        )));
        assert!(!agreement_workspace_stale(&ServiceError::Unavailable(
            "malformed agreement workspace ".to_owned()
        )));
        assert!(!agreement_workspace_stale(&ServiceError::Forbidden));
        assert!(!agreement_workspace_stale(&ServiceError::Conflict(
            "malformed agreement workspace".to_owned(),
            None
        )));
        assert!(!agreement_workspace_stale(&ServiceError::Unauthorized));
        let request = RequestDraft {
            agreement_id: "a1".to_owned(),
            agreement_version: 3,
            title: "Repair".to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            technician_id: "tech1".to_owned(),
            scheduled_at: None,
            key: "k1".to_owned(),
        };
        let lost = ServiceError::Unavailable("lost response".to_owned());
        let mut held = Some(request.clone());
        let created: Option<Result<String, ServiceError>> = Some(Err(lost.clone()));
        let workspace: Option<Result<String, ServiceError>> = Some(Ok("ready".to_owned()));
        let workspace_view = view(workspace.as_ref());
        let workspace_stale =
            matches!(&workspace_view, View::Fail(error) if agreement_workspace_stale(error));
        let error = match view(created.as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        assert!(request_replay_held(held.as_ref(), "a1", error.as_ref()) && !workspace_stale);
        assert!(held.as_ref().is_some_and(|draft| draft.key == "k1"));
        let stale_workspace: Option<Result<String, ServiceError>> = Some(Err(stale.clone()));
        let stale_view = view(stale_workspace.as_ref());
        let stale_now =
            matches!(&stale_view, View::Fail(error) if agreement_workspace_stale(error));
        assert!(stale_now);
        assert!(!(request_replay_held(held.as_ref(), "a1", error.as_ref()) && !stale_now));
        if stale_now {
            held = None;
        }
        assert!(!request_replay_held(held.as_ref(), "a1", error.as_ref()));
        assert!(!request_replay_held(Some(&request), "a2", Some(&lost)));
    }

    #[test]
    fn resume_open_only_in_exception() {
        assert!(resume_open(&job("j1", "exception")));
        assert!(!resume_open(&job("j1", "in_visit")));
        assert!(!resume_open(&job("j1", "dispatched")));
        assert!(!resume_open(&job("j1", "completed")));
        assert!(!resume_open(&job("j1", "open")));
    }

    #[test]
    fn resume_draft_ok_mirrors_wire_rules() {
        assert!(resume_draft_ok("Access restored"));
        assert!(resume_draft_ok("  Access restored  "));
        assert!(!resume_draft_ok(""));
        assert!(!resume_draft_ok("no"));
        assert!(!resume_draft_ok("  no  "));
        assert!(resume_draft_ok(&"x".repeat(3000)));
        assert!(!resume_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn visit_exception_open_only_dispatched_or_in_visit() {
        assert!(visit_exception_open(&job("j1", "dispatched")));
        assert!(visit_exception_open(&job("j1", "in_visit")));
        assert!(!visit_exception_open(&job("j1", "exception")));
        assert!(!visit_exception_open(&job("j1", "scheduled")));
        assert!(!visit_exception_open(&job("j1", "completed")));
        assert!(!visit_exception_open(&job("j1", "open")));
        assert!(!visit_exception_open(&job("j1", "cancelled")));
    }

    #[test]
    fn visit_exception_draft_ok_mirrors_wire_rules() {
        assert!(visit_exception_draft_ok("No access to plant room"));
        assert!(visit_exception_draft_ok("  No access to plant room  "));
        assert!(!visit_exception_draft_ok(""));
        assert!(!visit_exception_draft_ok("no"));
        assert!(!visit_exception_draft_ok("  no  "));
        assert!(visit_exception_draft_ok(&"x".repeat(3000)));
        assert!(!visit_exception_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn billing_release_open_only_completed() {
        assert!(billing_release_open(&job("j1", "completed")));
        assert!(!billing_release_open(&job("j1", "billed")));
        assert!(!billing_release_open(&job("j1", "in_visit")));
        assert!(!billing_release_open(&job("j1", "dispatched")));
        assert!(!billing_release_open(&job("j1", "exception")));
        assert!(!billing_release_open(&job("j1", "open")));
        assert!(!billing_release_open(&job("j1", "cancelled")));
    }

    #[test]
    fn billing_release_draft_ok_mirrors_wire_rules() {
        assert!(billing_release_draft_ok("Evidence reviewed and priced"));
        assert!(billing_release_draft_ok("  Evidence reviewed and priced  "));
        assert!(!billing_release_draft_ok(""));
        assert!(!billing_release_draft_ok("no"));
        assert!(!billing_release_draft_ok("  no  "));
        assert!(billing_release_draft_ok(&"x".repeat(3000)));
        assert!(!billing_release_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn cancel_open_only_open_scheduled_dispatched_exception() {
        assert!(cancel_open(&job("j1", "open")));
        assert!(cancel_open(&job("j1", "scheduled")));
        assert!(cancel_open(&job("j1", "dispatched")));
        assert!(cancel_open(&job("j1", "exception")));
        assert!(!cancel_open(&job("j1", "in_visit")));
        assert!(!cancel_open(&job("j1", "completed")));
        assert!(!cancel_open(&job("j1", "billed")));
        assert!(!cancel_open(&job("j1", "cancelled")));
    }

    #[test]
    fn cancel_draft_ok_mirrors_wire_rules() {
        assert!(cancel_draft_ok("Customer no longer needs the visit"));
        assert!(cancel_draft_ok("  Customer no longer needs the visit  "));
        assert!(!cancel_draft_ok(""));
        assert!(!cancel_draft_ok("no"));
        assert!(!cancel_draft_ok("  no  "));
        assert!(cancel_draft_ok(&"x".repeat(3000)));
        assert!(!cancel_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn unlocked_mutations_replay_held_lock_only_retryable_same_scope() {
        let lost = ServiceError::Unavailable("lost response".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let exc = ExceptionDraft {
            id: "e1".to_owned(),
            action: ExceptionAction::Acknowledge,
            expected_version: 1,
            owner_id: None,
            resolution: None,
            priority: None,
            reason: "Triaging now".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(exception_replay_held(Some(&exc), "e1", Some(&lost)));
        assert!(exception_replay_held(
            Some(&exc),
            "e1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!exception_replay_held(Some(&exc), "e2", Some(&lost)));
        assert!(!exception_replay_held(Some(&exc), "e1", Some(&conflict)));
        assert!(!exception_replay_held(Some(&exc), "e1", None));
        assert!(!exception_replay_held(None, "e1", Some(&lost)));
        let parts = PartsWant::Confirm(ExistingDraft {
            expected_version: 0,
            context_key: "ctx-1".to_owned(),
            reason: "Reviewed mapping".to_owned(),
            key: "k1".to_owned(),
        });
        assert!(parts_replay_held(Some(&parts), "ctx-1", Some(&lost)));
        assert!(!parts_replay_held(Some(&parts), "ctx-2", Some(&lost)));
        assert!(!parts_replay_held(Some(&parts), "ctx-1", Some(&conflict)));
        assert!(!parts_replay_held(None, "ctx-1", Some(&lost)));
        let review = AgreementReviewDraft {
            id: "a1".to_owned(),
            action: AgreementReviewAction::Activate,
            expected_version: 1,
            reason: "Approved".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(agreement_review_replay_held(Some(&review), "a1", Some(&lost)));
        assert!(!agreement_review_replay_held(Some(&review), "a2", Some(&lost)));
        assert!(!agreement_review_replay_held(
            Some(&review),
            "a1",
            Some(&ServiceError::Forbidden)
        ));
        assert!(!agreement_review_replay_held(None, "a1", Some(&lost)));
        let card = CardDraft {
            id: "c1".to_owned(),
            action: CardAct::Complete,
            expected_version: 1,
            owner_id: None,
            due_at: None,
            evidence: None,
            reason: "Evidence attached".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(card_replay_held(Some(&card), "c1", Some(&lost)));
        assert!(!card_replay_held(Some(&card), "c2", Some(&lost)));
        assert!(!card_replay_held(Some(&card), "c1", Some(&conflict)));
        assert!(!card_replay_held(None, "c1", Some(&lost)));
        let unlink = UnlinkDraft {
            id: "r1".to_owned(),
            expected_version: 1,
            reason: "Duplicate link".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(unlink_replay_held(Some(&unlink), "r1", Some(&lost)));
        assert!(!unlink_replay_held(Some(&unlink), "r2", Some(&lost)));
        assert!(!unlink_replay_held(Some(&unlink), "r1", None));
        assert!(!unlink_replay_held(None, "r1", Some(&lost)));
        let inbox = InboxDraft {
            id: "i1".to_owned(),
            act: InboxAct::MarkRead,
            key: "k1".to_owned(),
        };
        assert!(inbox_replay_held(Some(&inbox), "i1", Some(&lost)));
        assert!(!inbox_replay_held(Some(&inbox), "i2", Some(&lost)));
        assert!(!inbox_replay_held(Some(&inbox), "i1", Some(&conflict)));
        assert!(!inbox_replay_held(None, "i1", Some(&lost)));
        let decision = InitialDecisionDraft {
            id: "count-1".to_owned(),
            action: InitialCountAction::Submit,
            expected_version: 1,
            reason: None,
            attachment_set_ids: vec![],
            key: "k1".to_owned(),
        };
        assert!(initial_decision_replay_held(
            Some(&decision),
            "count-1",
            Some(&lost)
        ));
        assert!(!initial_decision_replay_held(
            Some(&decision),
            "count-2",
            Some(&lost)
        ));
        assert!(!initial_decision_replay_held(
            Some(&decision),
            "count-1",
            Some(&conflict)
        ));
        assert!(!initial_decision_replay_held(None, "count-1", Some(&lost)));
        let assign = InitialAssignDraft {
            id: "count-1".to_owned(),
            step_key: "step-1".to_owned(),
            user_id: "u1".to_owned(),
            expected_version: 1,
            record_version: 1,
            reason: "Reassign step".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(initial_assign_replay_held(
            Some(&assign),
            "count-1",
            "step-1",
            Some(&lost)
        ));
        assert!(!initial_assign_replay_held(
            Some(&assign),
            "count-1",
            "step-2",
            Some(&lost)
        ));
        assert!(!initial_assign_replay_held(
            Some(&assign),
            "count-2",
            "step-1",
            Some(&lost)
        ));
        assert!(!initial_assign_replay_held(
            Some(&assign),
            "count-1",
            "step-1",
            Some(&conflict)
        ));
        assert!(!initial_assign_replay_held(
            None,
            "count-1",
            "step-1",
            Some(&lost)
        ));
    }

    #[test]
    fn cancel_replay_held_locks_only_retryable_same_job() {
        let draft = CancelDraft {
            id: "j1".to_owned(),
            expected_version: 3,
            reason: "Customer no longer needs the visit".to_owned(),
            key: "k1".to_owned(),
        };
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        assert!(cancel_replay_held(Some(&draft), "j1", Some(&lost)));
        assert!(!cancel_replay_held(Some(&draft), "j2", Some(&lost)));
        assert!(!cancel_replay_held(
            Some(&draft),
            "j1",
            Some(&ServiceError::Conflict("Refresh".into(), None))
        ));
        assert!(!cancel_replay_held(None, "j1", Some(&lost)));
    }

    #[test]
    fn visit_lifecycle_replay_held_locks_only_retryable_same_job() {
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let visit = VisitDraft {
            id: "j1".to_owned(),
            action: DispatchAction::Schedule,
            expected_version: 3,
            technician_id: Some("t1".to_owned()),
            scheduled_at: Some(1_700_000_000_000),
            reason: "Customer confirmed the visit window".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(visit_replay_held(Some(&visit), "j1", Some(&lost)));
        assert!(visit_replay_held(
            Some(&visit),
            "j1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!visit_replay_held(Some(&visit), "j2", Some(&lost)));
        assert!(!visit_replay_held(Some(&visit), "j1", Some(&conflict)));
        assert!(!visit_replay_held(Some(&visit), "j1", None));
        assert!(!visit_replay_held(None, "j1", Some(&lost)));
        let complete = CompleteDraft {
            id: "j1".to_owned(),
            expected_version: 4,
            labor_minutes: 45,
            evidence: "Meter reading photo captured".to_owned(),
            customer_confirmation: "Site manager signed the visit note".to_owned(),
            reason: "Work finished on site".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(complete_replay_held(Some(&complete), "j1", Some(&lost)));
        assert!(!complete_replay_held(Some(&complete), "j2", Some(&lost)));
        assert!(!complete_replay_held(None, "j1", Some(&lost)));
        let resume = ResumeDraft {
            id: "j1".to_owned(),
            expected_version: 5,
            reason: "Access is available again".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(resume_replay_held(Some(&resume), "j1", Some(&lost)));
        assert!(!resume_replay_held(Some(&resume), "j1", Some(&conflict)));
        let exception = VisitExceptionDraft {
            id: "j1".to_owned(),
            expected_version: 6,
            reason: "Site is closed today".to_owned(),
            key: "k4".to_owned(),
        };
        assert!(visit_exception_replay_held(
            Some(&exception),
            "j1",
            Some(&lost)
        ));
        assert!(!visit_exception_replay_held(Some(&exception), "j2", Some(&lost)));
        let billing = BillingReleaseDraft {
            id: "j1".to_owned(),
            expected_version: 7,
            reason: "Reviewed evidence supports release".to_owned(),
            key: "k5".to_owned(),
        };
        assert!(billing_release_replay_held(Some(&billing), "j1", Some(&lost)));
        assert!(!billing_release_replay_held(Some(&billing), "j1", None));
        let reserve = ReserveDraft {
            id: "j1".to_owned(),
            expected_version: 8,
            warehouse_id: "w1".to_owned(),
            product_id: "p1".to_owned(),
            quantity_milli: 1000,
            expires_at: 1_700_000_000_000,
            reason: "Spare needed for the visit".to_owned(),
            key: "k6".to_owned(),
        };
        assert!(reserve_replay_held(Some(&reserve), "j1", Some(&lost)));
        assert!(!reserve_replay_held(Some(&reserve), "j2", Some(&lost)));
        assert!(!reserve_replay_held(None, "j1", Some(&lost)));
    }

    #[test]
    fn complete_submit_replays_same_job_only_and_blocks_in_flight_overwrite() {
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let complete = CompleteDraft {
            id: "j1".to_owned(),
            expected_version: 4,
            labor_minutes: 45,
            evidence: "Meter reading photo captured".to_owned(),
            customer_confirmation: "Site manager signed the visit note".to_owned(),
            reason: "Work finished on site".to_owned(),
            key: "k2".to_owned(),
        };
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", Some(&lost), false),
            CompleteSubmit::Replay
        );
        assert_eq!(
            complete_submit_of(
                Some(&complete),
                "j1",
                Some(&ServiceError::Unauthorized),
                false
            ),
            CompleteSubmit::Replay
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", Some(&lost), true),
            CompleteSubmit::Replay
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j2", Some(&lost), false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", Some(&conflict), false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", None, true),
            CompleteSubmit::Pending
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j2", None, true),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", None, false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(None, "j1", Some(&lost), false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(None, "j1", None, false),
            CompleteSubmit::Fresh
        );
    }

    #[test]
    fn visit_submit_replays_same_job_only_and_blocks_in_flight_overwrite() {
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let visit = VisitDraft {
            id: "j1".to_owned(),
            action: DispatchAction::Schedule,
            expected_version: 3,
            technician_id: Some("t1".to_owned()),
            scheduled_at: Some(1_700_000_000_000),
            reason: "Customer confirmed the visit window".to_owned(),
            key: "k1".to_owned(),
        };
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", Some(&lost), false),
            VisitSubmit::Replay
        );
        assert_eq!(
            visit_submit_of(
                Some(&visit),
                "j1",
                Some(&ServiceError::Unauthorized),
                false
            ),
            VisitSubmit::Replay
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", Some(&lost), true),
            VisitSubmit::Replay
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j2", Some(&lost), false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", Some(&conflict), false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", None, true),
            VisitSubmit::Pending
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j2", None, true),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", None, false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(None, "j1", Some(&lost), false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(None, "j1", None, false),
            VisitSubmit::Fresh
        );
    }

    #[test]
    fn reserve_open_needs_parts_role_and_open_states() {
        assert!(reserve_open(&job("j1", "open"), true));
        assert!(reserve_open(&job("j1", "scheduled"), true));
        assert!(!reserve_open(&job("j1", "open"), false));
        assert!(!reserve_open(&job("j1", "dispatched"), true));
        assert!(!reserve_open(&job("j1", "in_visit"), true));
        assert!(!reserve_open(&job("j1", "completed"), true));
        assert!(!reserve_open(&job("j1", "cancelled"), true));
        let mut quiet = job("j1", "open");
        quiet.can_work = false;
        assert!(!reserve_open(&quiet, true));
    }

    #[test]
    fn spare_choices_skip_unavailable_and_malformed_rows() {
        let rows = vec![
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p1","sku":"VLV-1","product_name":"Valve","unit":"pcs","tracking_mode":"none","available_milli":2500}),
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p2","sku":"OLD-1","product_name":"Gasket","unit":"pcs","tracking_mode":"none","available_milli":0}),
            json!({"warehouse_id":"wh2","product_id":"p3","sku":"X","available_milli":5}),
            json!({"warehouse_id":"","warehouse_name":"Main","product_id":"p4","sku":"Y","product_name":"Bolt","unit":"pcs","tracking_mode":"none","available_milli":5}),
            json!({"warehouse_id":"wh3","warehouse_name":"Port","product_id":"p5","sku":"FLT-9","product_name":"Filter","unit":"pcs","tracking_mode":"lot","available_milli":"many"}),
        ];
        let choices = spare_choices(&rows);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].warehouse_id, "wh1");
        assert_eq!(choices[0].product_id, "p1");
        assert_eq!(choices[0].label, "Valve · VLV-1 · Main");
        assert_eq!(choices[0].available_milli, 2500);
        assert!(spare_choices(&[]).is_empty());
    }

    #[test]
    fn quantity_milli_parses_decimal_to_milli() {
        assert_eq!(quantity_milli_of("1"), Some(1000));
        assert_eq!(quantity_milli_of("0.001"), Some(1));
        assert_eq!(quantity_milli_of("1.5"), Some(1500));
        assert_eq!(quantity_milli_of("2.250"), Some(2250));
        assert_eq!(quantity_milli_of(" 3 "), Some(3000));
        assert_eq!(quantity_milli_of("0"), None);
        assert_eq!(quantity_milli_of("0.000"), None);
        assert_eq!(quantity_milli_of("1.2345"), None);
        assert_eq!(quantity_milli_of("-1"), None);
        assert_eq!(quantity_milli_of("1e3"), None);
        assert_eq!(quantity_milli_of("abc"), None);
        assert_eq!(quantity_milli_of(""), None);
        assert_eq!(quantity_milli_of(".5"), None);
        assert_eq!(quantity_milli_of("9007199254740992"), None);
        assert_eq!(milli_label(0), "0");
        assert_eq!(milli_label(1), "0.001");
        assert_eq!(milli_label(1500), "1.5");
        assert_eq!(milli_label(2000), "2");
        assert_eq!(milli_label(-5), "0");
    }

    #[test]
    fn reserve_draft_ok_mirrors_wire_rules() {
        let choice = SpareChoice {
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            label: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            available_milli: 2500,
        };
        assert!(reserve_draft_ok(
            Some(&choice),
            "2.5",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "2.501",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "0",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(Some(&choice), "1", "", "Needed for repair"));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "1",
            "2030-01-01T09:00:00",
            "no"
        ));
        assert!(!reserve_draft_ok(
            None,
            "1",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
    }

    #[test]
    fn issue_open_needs_parts_role_and_in_visit() {
        assert!(issue_open(&job("j1", "in_visit"), true));
        assert!(!issue_open(&job("j1", "in_visit"), false));
        assert!(!issue_open(&job("j1", "open"), true));
        assert!(!issue_open(&job("j1", "dispatched"), true));
        assert!(!issue_open(&job("j1", "exception"), true));
        assert!(!issue_open(&job("j1", "completed"), true));
        let mut quiet = job("j1", "in_visit");
        quiet.can_work = false;
        assert!(!issue_open(&quiet, true));
    }

    #[test]
    fn issue_choices_join_reservations_to_stock_and_skip_spent() {
        let parts = vec![
            json!({"id":"res1","warehouse_id":"wh1","product_id":"p1","quantity_milli":2500,"consumed_milli":1000,"released_milli":500,"expires_at":1800000000000_i64}),
            json!({"id":"res2","warehouse_id":"wh1","product_id":"p1","quantity_milli":1000,"consumed_milli":1000,"released_milli":0,"expires_at":1800000000000_i64}),
            json!({"id":"res3","warehouse_id":"wh9","product_id":"p9","quantity_milli":1000,"consumed_milli":0,"released_milli":0,"expires_at":1800000000000_i64}),
            json!({"id":"res4","warehouse_id":"wh1","product_id":"p2","quantity_milli":1000,"expires_at":1800000000000_i64}),
        ];
        let stock = vec![
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p1","sku":"VLV-1","product_name":"Valve","unit":"pcs","tracking_mode":"lot","available_milli":9000}),
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p2","sku":"GSK-1","product_name":"Gasket","unit":"pcs","tracking_mode":"none","available_milli":9000}),
        ];
        let choices = issue_choices(&parts, &stock);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].reservation_id, "res1");
        assert_eq!(choices[0].warehouse_id, "wh1");
        assert_eq!(choices[0].product_id, "p1");
        assert_eq!(choices[0].label, "Valve · VLV-1 · Main");
        assert_eq!(choices[0].tracking_mode, "lot");
        assert_eq!(choices[0].remaining_milli, 1000);
        assert!(issue_choices(&[], &stock).is_empty());
    }

    #[test]
    fn issue_lots_filter_by_warehouse_product_and_label() {
        let rows = vec![
            json!({"lot_id":"lot1","warehouse_id":"wh1","product_id":"p1","lot_code":"L7","serial_number":null,"quantity_milli":800,"version":2,"expiry_date":null}),
            json!({"lot_id":"ser1","warehouse_id":"wh1","product_id":"p1","lot_code":null,"serial_number":"SN-9","quantity_milli":1000,"version":1,"expiry_date":null}),
            json!({"lot_id":"lot2","warehouse_id":"wh2","product_id":"p1","lot_code":"L8","serial_number":null,"quantity_milli":800,"version":1,"expiry_date":null}),
            json!({"lot_id":"lot3","warehouse_id":"wh1","product_id":"p1","lot_code":"L9","serial_number":null,"quantity_milli":0,"version":1,"expiry_date":null}),
            json!({"lot_id":"lot4","warehouse_id":"wh1","product_id":"p1","lot_code":"L10","serial_number":null,"quantity_milli":800,"version":0,"expiry_date":null}),
        ];
        let lots = issue_lots(&rows, "wh1", "p1");
        assert_eq!(lots.len(), 2);
        assert_eq!(lots[0].lot_id, "lot1");
        assert_eq!(lots[0].label, "L7");
        assert_eq!(lots[0].quantity_milli, 800);
        assert_eq!(lots[0].version, 2);
        assert_eq!(lots[1].label, "SN-9");
        assert!(issue_lots(&rows, "wh9", "p1").is_empty());
    }

    #[test]
    fn issue_draft_ok_mirrors_wire_rules() {
        let plain = IssueChoice {
            reservation_id: "res1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            label: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            remaining_milli: 2500,
        };
        assert!(issue_draft_ok(
            Some(&plain),
            "2.5",
            "2026-01-15",
            "",
            &[],
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&plain),
            "2.501",
            "2026-01-15",
            "",
            &[],
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&plain),
            "1",
            "2026-02-30",
            "",
            &[],
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&plain),
            "1",
            "2026-01-15",
            "",
            &[],
            "no"
        ));
        assert!(!issue_draft_ok(None, "1", "2026-01-15", "", &[], "Fitted valve"));
        let tracked = IssueChoice {
            tracking_mode: "lot".to_owned(),
            ..plain.clone()
        };
        let lots = vec![
            IssueLot {
                lot_id: "lot1".to_owned(),
                label: "L7".to_owned(),
                quantity_milli: 600,
                version: 2,
            },
            IssueLot {
                lot_id: "lot2".to_owned(),
                label: "L8".to_owned(),
                quantity_milli: 500,
                version: 1,
            },
        ];
        assert!(issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=0.6, lot2=0.4",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=0.6",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1.2",
            "2026-01-15",
            "lot1=1.2",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot9=1",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=0.5, lot1=0.5",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=1",
            &[],
            "Fitted valve"
        ));
    }

    #[test]
    fn issue_allocations_bind_lot_versions_and_reject_gaps() {
        let lots = vec![
            IssueLot {
                lot_id: "lot1".to_owned(),
                label: "L7".to_owned(),
                quantity_milli: 600,
                version: 2,
            },
            IssueLot {
                lot_id: "lot2".to_owned(),
                label: "L8".to_owned(),
                quantity_milli: 500,
                version: 1,
            },
        ];
        let pairs = issue_lot_quantities_of("lot1=0.6, lot2 = 0.4").expect("pairs");
        let allocations = issue_allocations(&lots, &pairs).expect("allocations");
        assert_eq!(allocations.len(), 2);
        assert_eq!(allocations[0].lot_id, "lot1");
        assert_eq!(allocations[0].quantity_milli, 600);
        assert_eq!(allocations[0].balance_version, 2);
        assert_eq!(allocations[1].balance_version, 1);
        assert_eq!(issue_lot_quantities_of("").expect("empty"), Vec::new());
        assert!(issue_lot_quantities_of("lot1").is_none());
        assert!(issue_lot_quantities_of("=1").is_none());
        assert!(issue_lot_quantities_of("lot1=").is_none());
        assert!(issue_allocations(&lots, &issue_lot_quantities_of("lot1=0.7").expect("pairs")).is_none());
        assert!(issue_allocations(
            &lots,
            &issue_lot_quantities_of("lot1=0.3, lot1=0.3").expect("pairs")
        )
        .is_none());
    }

    #[test]
    fn issue_replay_held_locks_only_retryable_same_job() {
        let draft = IssueDraft {
            id: "j1".to_owned(),
            expected_version: 3,
            reservation_id: "res1".to_owned(),
            quantity_milli: 1000,
            entry_date: "2026-01-15".to_owned(),
            allocations: Vec::new(),
            reason: "Fitted valve".to_owned(),
            key: "k1".to_owned(),
        };
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        assert!(issue_replay_held(Some(&draft), "j1", Some(&lost)));
        assert!(!issue_replay_held(Some(&draft), "j2", Some(&lost)));
        assert!(!issue_replay_held(
            Some(&draft),
            "j1",
            Some(&ServiceError::Conflict("Refresh".into(), None))
        ));
        assert!(!issue_replay_held(None, "j1", Some(&lost)));
    }

    #[test]
    fn conflict_error_line_and_retry() {
        let err = ServiceError::Conflict(
            "Refresh the service order before continuing.".to_owned(),
            None,
        );
        assert_eq!(
            error_line(&err),
            "Refresh the service order before continuing."
        );
        assert!(!retryable(&err));
    }

    #[test]
    fn open_draft_ok_mirrors_wire_rules() {
        assert!(open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(open_draft_ok(
            "pol1",
            "user1",
            "  Site locked  ",
            "Gate locked",
            "critical"
        ));
        assert!(!open_draft_ok(
            "",
            "user1",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "no",
            "Gate locked",
            "normal"
        ));
        assert!(open_draft_ok(
            "pol1",
            "user1",
            &"x".repeat(160),
            "Gate locked",
            "high"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            &"x".repeat(161),
            "Gate locked",
            "high"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "no",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "Gate locked",
            "urgent"
        ));
        assert!(!open_draft_ok(
            "pol1",
            &"x".repeat(181),
            "Site locked",
            "Gate locked",
            "normal"
        ));
    }

    #[test]
    fn open_replay_held_and_receipt_matching() {
        let draft = OpenDraft {
            job_id: "job1".to_owned(),
            source_version: 3,
            policy_id: "pol1".to_owned(),
            policy_version: 2,
            title: "Site locked".to_owned(),
            issue: "Gate locked on arrival".to_owned(),
            priority: "high".to_owned(),
            owner_id: "user1".to_owned(),
            key: "k1".to_owned(),
        };
        let err = ServiceError::Unavailable("lost response".to_owned());
        assert!(open_replay_held(Some(&draft), "job1", Some(&err)));
        assert!(open_replay_held(
            Some(&draft),
            "job1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!open_replay_held(Some(&draft), "job2", Some(&err)));
        assert!(!open_replay_held(None, "job1", Some(&err)));
        assert!(!open_replay_held(
            Some(&draft),
            "job1",
            Some(&ServiceError::Conflict("changed".to_owned(), None))
        ));
        assert!(!open_replay_held(Some(&draft), "job1", None));
        let mut good = exc("open");
        good.id = "operations-exception-k1".to_owned();
        good.title = "Site locked".to_owned();
        good.issue = "Gate locked on arrival".to_owned();
        good.version = 1;
        assert!(open_receipt_matches(&draft, &good));
        let mut wrong_id = good.clone();
        wrong_id.id = "operations-exception-k2".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_id));
        let mut wrong_title = good.clone();
        wrong_title.title = "Other".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_title));
        let mut wrong_source = good.clone();
        wrong_source.source_id = "job9".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_source));
    }

    #[test]
    fn support_helpers_trim_title_and_route_text() {
        let case = Support {
            id: "t1".to_owned(),
            title: "  Gate locked  ".to_owned(),
            issue: "Gate locked on arrival".to_owned(),
            status: "open".to_owned(),
            source_kind: "field_service".to_owned(),
            version: 2,
        };
        assert_eq!(support_title(&case), "Gate locked");
        assert_eq!(
            support_managed_text(true),
            "This case is managed in Field Service. Continue its service order to change its state."
        );
        assert_eq!(
            support_managed_text(false),
            "Support case readback. Continue in the Support workspace to manage this case."
        );
    }

    fn card(status: &str, eligible: bool) -> Card {
        Card {
            id: "card1".to_owned(),
            title: "Confirm site access".to_owned(),
            status: status.to_owned(),
            source_id: "job1".to_owned(),
            source_title: "Compressor fault".to_owned(),
            source_href: "/field-service/job1".to_owned(),
            owner_id: "user1".to_owned(),
            owner_name: Some("User One".to_owned()),
            owner_eligible: eligible,
            due_at: 1_800_000_000_000,
            version: 2,
            completion_evidence: None,
        }
    }

    #[test]
    fn card_actions_follow_status_and_rights() {
        assert_eq!(
            card_actions(&card("open", true), true, false),
            vec![CardAct::Complete]
        );
        assert_eq!(
            card_actions(&card("open", true), true, true),
            vec![CardAct::Complete, CardAct::Reassign, CardAct::Cancel]
        );
        assert_eq!(
            card_actions(&card("open", false), true, true),
            vec![CardAct::Reassign, CardAct::Cancel]
        );
        assert!(card_actions(&card("open", true), false, true).is_empty());
        assert!(card_actions(&card("completed", true), true, true).is_empty());
        assert!(card_actions(&card("cancelled", true), true, true).is_empty());
    }

    #[test]
    fn card_source_href_only_accepts_field_service_relative_path() {
        assert_eq!(
            card_source_href(&card("open", true)),
            Some("/field-service/job1")
        );
        let mut absolute = card("open", true);
        absolute.source_href = "https://example.com/field-service/job1".to_owned();
        assert_eq!(card_source_href(&absolute), None);
        let mut other_path = card("open", true);
        other_path.source_href = "/finance/invoices/inv1".to_owned();
        assert_eq!(card_source_href(&other_path), None);
        let mut nested = card("open", true);
        nested.source_href = "/field-service/job1/extra".to_owned();
        assert_eq!(card_source_href(&nested), None);
        let mut blank = card("open", true);
        blank.source_href = "/field-service/".to_owned();
        assert_eq!(card_source_href(&blank), None);
        let mut overview = card("open", true);
        overview.source_href = "/field-service/job1/overview".to_owned();
        assert_eq!(
            card_source_href(&overview),
            Some("/field-service/job1/overview")
        );
        let mut deep = card("open", true);
        deep.source_href = "/field-service/job1/overview/extra".to_owned();
        assert_eq!(card_source_href(&deep), None);
    }

    #[test]
    fn collab_drafts_mirror_wire_rules() {
        assert!(link_draft_ok(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "support_ticket",
            "t1",
            "support_ticket",
            "t2",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "field_service_order",
            "job1",
            "field_service_order",
            "job1",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "no"
        ));
        assert!(unlink_draft_ok("Duplicate link"));
        assert!(!unlink_draft_ok("no"));
        assert!(new_card_draft_ok(
            "job1",
            "Confirm access",
            "user1",
            "2030-01-01T09:00:00",
            "Site contact needed"
        ));
        assert!(!new_card_draft_ok(
            "job1",
            "Confirm access",
            "user1",
            "",
            "Site contact needed"
        ));
        assert!(!new_card_draft_ok(
            "",
            "Confirm access",
            "user1",
            "2030-01-01T09:00:00",
            "Site contact needed"
        ));
        assert!(card_draft_ok(
            CardAct::Complete,
            "",
            "",
            "Gate code shared",
            "Access confirmed"
        ));
        assert!(!card_draft_ok(
            CardAct::Complete,
            "",
            "",
            "no",
            "Access confirmed"
        ));
        assert!(card_draft_ok(
            CardAct::Reassign,
            "user2",
            "2030-01-01T09:00:00",
            "",
            "Owner away"
        ));
        assert!(!card_draft_ok(
            CardAct::Reassign,
            "",
            "2030-01-01T09:00:00",
            "",
            "Owner away"
        ));
        assert!(card_draft_ok(CardAct::Cancel, "", "", "", "No longer needed"));
    }

    #[test]
    fn collab_rows_join_source_and_owner() {
        let rel = Relation {
            id: "rel1".to_owned(),
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            target_type: "support_ticket".to_owned(),
            target_id: "t1".to_owned(),
            relation: "related".to_owned(),
            status: "active".to_owned(),
            version: 1,
        };
        let row = relation_row(&rel);
        assert_eq!(
            row.title,
            "field_service_order · job1 · related · support_ticket · t1"
        );
        assert_eq!(row.sub, "active · 1");
        assert_eq!(row.tag, "related");
        let row = card_row(&card("open", true));
        assert_eq!(row.title, "Confirm site access");
        assert_eq!(row.sub, "Compressor fault · User One · open");
        assert_eq!(row.tag, "open");
        assert_eq!(card_owner_label(&card("open", true)), "User One");
        let mut unnamed = card("open", true);
        unnamed.owner_name = None;
        assert_eq!(card_owner_label(&unnamed), "user1");
        assert_eq!(card_row(&unnamed).sub, "Compressor fault · user1 · open");
    }

    use crate::port::{InitialCountBranch, InitialCountReadiness, InitialCountSelection};

    fn count_workspace() -> InitialCountWorkspace {
        InitialCountWorkspace {
            company_id: "co1".to_owned(),
            available: true,
            currency: None,
            document_currency: Some("THB".to_owned()),
            context_key: None,
            unavailable_reason: Some("selection-required".to_owned()),
            can_prepare: false,
            can_create_warehouse: true,
            can_create_product: true,
            selection: InitialCountSelection {
                warehouse_id: None,
                product_id: None,
                count_date: None,
            },
            readiness: InitialCountReadiness {
                schema_available: true,
                posting_configured: true,
                variance_account_available: false,
                posting_period_available: false,
            },
            branches: vec![InitialCountBranch {
                id: "br1".to_owned(),
                name: "Bangkok".to_owned(),
            }],
            warehouses: Vec::new(),
            products: Vec::new(),
            record: None,
        }
    }

    #[test]
    fn stock_master_open_follows_server_flags() {
        let mut ws = count_workspace();
        assert!(stock_warehouse_open(&ws));
        assert!(stock_product_open(&ws));
        ws.can_create_warehouse = false;
        ws.can_create_product = false;
        assert!(!stock_warehouse_open(&ws));
        assert!(!stock_product_open(&ws));
        ws.can_create_warehouse = true;
        ws.branches.clear();
        assert!(!stock_warehouse_open(&ws));
        ws.available = false;
        ws.can_create_product = true;
        assert!(!stock_product_open(&ws));
        ws.available = true;
        ws.can_create_warehouse = true;
        ws.can_create_product = true;
        ws.branches = vec![InitialCountBranch {
            id: "br1".to_owned(),
            name: "Bangkok".to_owned(),
        }];
        ws.record = Some(InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "12.500".to_owned(),
            counted_value: "12500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        });
        assert!(!stock_warehouse_open(&ws));
        assert!(!stock_product_open(&ws));
    }

    #[test]
    fn stock_branch_preparation_needed_when_no_branch() {
        let mut ws = count_workspace();
        assert!(!stock_branch_preparation_needed(&ws));
        ws.branches.clear();
        assert!(stock_branch_preparation_needed(&ws));
        assert!(!stock_warehouse_open(&ws));
        ws.can_create_warehouse = false;
        assert!(!stock_branch_preparation_needed(&ws));
        ws.can_create_warehouse = true;
        ws.available = false;
        assert!(!stock_branch_preparation_needed(&ws));
    }

    #[test]
    fn stock_warehouse_draft_gates_branch_code_name() {
        let ws = count_workspace();
        assert!(stock_warehouse_draft_ok(&ws, "br1", "WH1", "Main warehouse"));
        assert!(stock_warehouse_draft_ok(
            &ws,
            " br1 ",
            " WH1 ",
            " Main warehouse "
        ));
        assert!(!stock_warehouse_draft_ok(&ws, "br2", "WH1", "Main warehouse"));
        assert!(!stock_warehouse_draft_ok(&ws, "br1", "W", "Main warehouse"));
        assert!(!stock_warehouse_draft_ok(&ws, "br1", "WH1", "x"));
        assert!(!stock_warehouse_draft_ok(&ws, "", "WH1", "Main warehouse"));
    }

    #[test]
    fn stock_product_draft_gates_fields() {
        assert!(stock_product_draft_ok("SKU1", "Filter", "", "none", "12.50", ""));
        assert!(stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "lot",
            "12.50",
            "700"
        ));
        assert!(stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "serial",
            "12.50",
            "700"
        ));
        assert!(!stock_product_draft_ok("SKU1", "Filter", "each", "", "12.50", "0"));
        assert!(!stock_product_draft_ok("S", "Filter", "each", "none", "12.50", "0"));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "x",
            "each",
            "none",
            "12.50",
            "0"
        ));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "batch",
            "12.50",
            "0"
        ));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "none",
            "12.500",
            "0"
        ));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "none",
            "12.50",
            "10001"
        ));
        assert!(!stock_product_draft_ok("SKU1", "Filter", "each", "none", "12.50", "-1"));
        assert_eq!(stock_tax_of(""), Some(0));
        assert_eq!(stock_tax_of(" 700 "), Some(700));
        assert_eq!(stock_tax_of("7.5"), None);
    }

    fn inbox_item(read_at: Option<i64>, archived_at: Option<i64>) -> InboxItem {
        InboxItem {
            id: "d1".to_owned(),
            event_id: "evt-1".to_owned(),
            delivered_at: 1_700_000_000_000,
            read_at,
            archived_at,
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            source_version: 3,
            category: "work".to_owned(),
            preview: "Visit scheduled".to_owned(),
            href: "/field-service/job1".to_owned(),
        }
    }

    #[test]
    fn inbox_actions_follow_state_and_write_right() {
        assert_eq!(
            inbox_actions(&inbox_item(None, None), true),
            vec![InboxAct::MarkRead, InboxAct::Archive]
        );
        assert_eq!(
            inbox_actions(&inbox_item(Some(1_700_000_100_000), None), true),
            vec![InboxAct::MarkUnread, InboxAct::Archive]
        );
        assert_eq!(
            inbox_actions(&inbox_item(Some(1_700_000_100_000), Some(1_700_000_200_000)), true),
            vec![InboxAct::MarkUnread, InboxAct::Restore]
        );
        assert!(inbox_actions(&inbox_item(None, None), false).is_empty());
        let mut unnamed = inbox_item(None, None);
        unnamed.id = "  ".to_owned();
        assert!(inbox_actions(&unnamed, true).is_empty());
        assert!(inbox_draft_ok(
            InboxAct::Archive,
            &inbox_item(None, None),
            true
        ));
        assert!(!inbox_draft_ok(
            InboxAct::Restore,
            &inbox_item(None, None),
            true
        ));
        assert!(!inbox_draft_ok(
            InboxAct::MarkRead,
            &inbox_item(None, None),
            false
        ));
    }

    #[test]
    fn inbox_row_joins_preview_source_and_state() {
        let row = inbox_row(&inbox_item(None, None));
        assert_eq!(row.id, "d1");
        assert_eq!(row.title, "Visit scheduled");
        assert_eq!(row.tag, "unread");
        assert!(row.sub.contains("field_service_order"));
        assert!(row.sub.contains("job1"));
        assert_eq!(
            inbox_row(&inbox_item(Some(1_700_000_100_000), None)).tag,
            "read"
        );
        assert_eq!(
            inbox_row(&inbox_item(None, Some(1_700_000_200_000))).tag,
            "archived"
        );
        let mut blank = inbox_item(None, None);
        blank.preview = "  ".to_owned();
        assert_eq!(inbox_row(&blank).title, "work · field_service_order");
    }

    #[test]
    fn inbox_receipt_matches_draft_action() {
        let draft = InboxDraft {
            id: "d1".to_owned(),
            act: InboxAct::MarkRead,
            key: "key-1".to_owned(),
        };
        let read = InboxReceipt {
            id: "d1".to_owned(),
            read_at: Some(1_700_000_100_000),
            archived_at: None,
        };
        assert!(inbox_receipt_matches(&draft, &read));
        assert!(!inbox_receipt_matches(
            &draft,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: None,
            }
        ));
        assert!(!inbox_receipt_matches(
            &draft,
            &InboxReceipt {
                id: "d2".to_owned(),
                read_at: Some(1_700_000_100_000),
                archived_at: None,
            }
        ));
        let archive = InboxDraft {
            act: InboxAct::Archive,
            ..draft.clone()
        };
        assert!(inbox_receipt_matches(
            &archive,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: Some(1_700_000_200_000),
            }
        ));
        let restore = InboxDraft {
            act: InboxAct::Restore,
            ..draft
        };
        assert!(inbox_receipt_matches(
            &restore,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: None,
            }
        ));
        assert!(!inbox_receipt_matches(
            &restore,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: Some(1_700_000_200_000),
            }
        ));
    }

    fn order_agreement(id: &str, customer: &str, branch: &str, dept: Option<&str>) -> Agreement {
        Agreement {
            id: id.to_owned(),
            title: "Annual cover".to_owned(),
            status: "active".to_owned(),
            version: 2,
            customer_id: customer.to_owned(),
            customer_name: "Existing Co".to_owned(),
            branch_id: branch.to_owned(),
            department_id: dept.map(str::to_owned),
            asset_id: None,
            asset_code: None,
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            currency: "THB".to_owned(),
            visit_rate_minor: 150_000,
            warranty_discount_bps: 500,
            can_review: false,
            can_activate: false,
            can_reject: false,
            can_retire: false,
            can_request: true,
        }
    }

    fn order_source_sample() -> OrderCreateSource {
        OrderCreateSource {
            can_create_order: true,
            can_use_asset_references: true,
            tickets: vec![TicketReference {
                id: "ticket1".to_owned(),
                title: "Compressor down".to_owned(),
                version: 2,
                customer_id: "party1".to_owned(),
                branch_id: "br1".to_owned(),
                department_id: Some("dept1".to_owned()),
            }],
            agreements: vec![
                order_agreement("agr1", "party1", "br1", Some("dept1")),
                order_agreement("agr-other-customer", "party2", "br1", Some("dept1")),
                order_agreement("agr-other-branch", "party1", "br2", Some("dept1")),
                order_agreement("agr-no-dept", "party1", "br1", None),
            ],
            assets: vec![AgreementAsset {
                id: "asset1".to_owned(),
                code: "CMP-1".to_owned(),
                name: "Compressor".to_owned(),
                version: 3,
                branch_id: "br1".to_owned(),
                department_id: Some("dept1".to_owned()),
            }],
        }
    }

    #[test]
    fn order_draft_gates_on_role_ticket_and_agreement_match() {
        let source = order_source_sample();
        let people = vec![Person {
            id: "tech1".to_owned(),
            name: "Tech One".to_owned(),
        }];
        assert!(order_create_open(&source));
        assert!(order_draft_ok(
            &source, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "Plant 2", ""
        ));
        assert!(order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "asset1",
            "tech1",
            "Compressor fault",
            "Plant 2",
            "2024-03-01T09:00:00"
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr-other-customer",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr-other-branch",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr-no-dept",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket-missing",
            "agr1",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "",
            "tech-other",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "asset-other-branch",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source, &people, "ticket1", "agr1", "", "tech1", "no", "Plant 2", ""
        ));
        assert!(!order_draft_ok(
            &source, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "no", ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            "not-a-date"
        ));

        let mut denied = order_source_sample();
        denied.can_create_order = false;
        assert!(!order_create_open(&denied));
        assert!(!order_draft_ok(
            &denied, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "Plant 2", ""
        ));

        let mut no_assets = order_source_sample();
        no_assets.can_use_asset_references = false;
        assert!(!order_draft_ok(
            &no_assets,
            &people,
            "ticket1",
            "agr1",
            "asset1",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(order_draft_ok(
            &no_assets, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "Plant 2", ""
        ));
    }

    #[test]
    fn order_agreements_and_asset_resolution_match_ticket() {
        let source = order_source_sample();
        let ticket = &source.tickets[0];
        let eligible = order_agreements_for(&source, ticket);
        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0].id, "agr1");
        let assets = order_assets_for(&source, ticket);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, "asset1");

        let mut covered = order_agreement("agr-covered", "party1", "br1", Some("dept1"));
        covered.asset_id = Some("asset-covered".to_owned());
        covered.asset_code = Some("CMP-9".to_owned());
        assert_eq!(
            order_asset_of(&source, &covered, ""),
            Some("asset-covered".to_owned())
        );
        assert_eq!(
            order_asset_of(&source, &covered, "asset1"),
            Some("asset-covered".to_owned())
        );

        let plain = order_agreement("agr1", "party1", "br1", Some("dept1"));
        assert_eq!(order_asset_of(&source, &plain, ""), None);
        assert_eq!(
            order_asset_of(&source, &plain, " asset1 "),
            Some("asset1".to_owned())
        );
        let mut no_refs = order_source_sample();
        no_refs.can_use_asset_references = false;
        assert_eq!(order_asset_of(&no_refs, &plain, "asset1"), None);

        let mut draft_source = order_source_sample();
        draft_source.agreements[0].asset_id = Some("asset-covered".to_owned());
        let people = vec![Person {
            id: "tech1".to_owned(),
            name: "Tech One".to_owned(),
        }];
        assert!(order_draft_ok(
            &draft_source,
            &people,
            "ticket1",
            "agr1",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &draft_source,
            &people,
            "ticket1",
            "agr1",
            "asset1",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
    }

    #[test]
    fn executive_breakdowns_match_server_gates() {
        assert_eq!(
            ExecutiveMetric::Open.breakdowns(),
            vec![
                ExecutiveBreakdown::Default,
                ExecutiveBreakdown::Status,
                ExecutiveBreakdown::Branch,
                ExecutiveBreakdown::Department,
            ]
        );
        assert_eq!(
            ExecutiveMetric::Billing.breakdowns(),
            vec![
                ExecutiveBreakdown::Default,
                ExecutiveBreakdown::Month,
                ExecutiveBreakdown::Branch,
                ExecutiveBreakdown::Department,
            ]
        );
        assert_eq!(
            ExecutiveMetric::Completion.breakdowns(),
            ExecutiveBreakdown::ALL.to_vec()
        );
        assert_eq!(
            executive_metric_of("field-visit-completion"),
            Some(ExecutiveMetric::Completion)
        );
        assert_eq!(executive_metric_of("nope"), None);
        assert_eq!(
            executive_breakdown_of("technician"),
            Some(ExecutiveBreakdown::Technician)
        );
        assert_eq!(executive_breakdown_of("nope"), None);
    }

    #[test]
    fn executive_day_millis_parses_strict_dates() {
        assert_eq!(executive_day_millis("2026-01-01"), Some(1_767_225_600_000));
        assert_eq!(executive_day_millis("2024-02-29"), Some(1_709_164_800_000));
        assert_eq!(executive_day_millis(" 2026-01-01 "), Some(1_767_225_600_000));
        assert_eq!(executive_day_millis("2023-02-29"), None);
        assert_eq!(executive_day_millis("2026-13-01"), None);
        assert_eq!(executive_day_millis("2026-00-10"), None);
        assert_eq!(executive_day_millis("2026-01-00"), None);
        assert_eq!(executive_day_millis("2026/01/01"), None);
        assert_eq!(executive_day_millis("2026-1-01"), None);
        assert_eq!(executive_day_millis("2026-01-01T00:00:00"), None);
        assert_eq!(executive_day_millis(""), None);
    }

    #[test]
    fn executive_query_of_gates_metric_combinations() {
        let open = executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Status,
            "2026-01-01",
            "2026-01-31",
            "",
        )
        .expect("open by status");
        assert_eq!(open.from_at, 1_767_225_600_000);
        assert_eq!(open.to_at, 1_767_225_600_000 + 30 * 86_400_000);
        assert!(executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Status,
            "2026-01-01",
            "2026-01-31",
            "scheduled",
        )
        .is_none());
        assert!(executive_query_of(
            ExecutiveMetric::Billing,
            ExecutiveBreakdown::Status,
            "2026-01-01",
            "2026-01-31",
            "",
        )
        .is_none());
        let completion = executive_query_of(
            ExecutiveMetric::Completion,
            ExecutiveBreakdown::Technician,
            "2026-01-01",
            "2026-01-31",
            " scheduled ",
        )
        .expect("completion search");
        assert_eq!(completion.search, "scheduled");
        assert!(executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Default,
            "2026-02-01",
            "2026-01-01",
            "",
        )
        .is_none());
        assert!(executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Default,
            "not-a-date",
            "2026-01-01",
            "",
        )
        .is_none());
    }

    #[test]
    fn executive_rows_render_report_facts() {
        let counted = executive_row(&ExecutiveRow {
            label: "open".to_owned(),
            value: Some("2".to_owned()),
            numerator: None,
            denominator: None,
        });
        assert_eq!(counted.title, "open");
        assert_eq!(counted.sub, "2");
        let completion = executive_row(&ExecutiveRow {
            label: "Field visits".to_owned(),
            value: None,
            numerator: Some("3".to_owned()),
            denominator: Some("10".to_owned()),
        });
        assert_eq!(completion.sub, "3 of 10 completed");
        let source = executive_source_row(&ExecutiveSource {
            label: "open".to_owned(),
            id: "job1".to_owned(),
            status: "open".to_owned(),
            version: 4,
        });
        assert_eq!(source.title, "job1");
        assert_eq!(source.sub, "open · open");
        assert_eq!(source.tag, "4");
        let evidence = executive_evidence_row(&ExecutiveEvidenceRow {
            id: "job9".to_owned(),
            status: "completed".to_owned(),
            scheduled_at: Some(1_767_225_600_000),
            visit_completed_at: None,
            version: 7,
        });
        assert_eq!(evidence.title, "job9");
        assert!(evidence.sub.contains("completed"));
        assert!(evidence.sub.contains("2026-01-01T00:00:00"));
        assert_eq!(evidence.tag, "7");
    }

    #[test]
    fn executive_next_cursor_pages_past_the_limit() {
        let row = |id: &str, at: Option<i64>| ExecutiveEvidenceRow {
            id: id.to_owned(),
            status: "scheduled".to_owned(),
            scheduled_at: at,
            visit_completed_at: None,
            version: 1,
        };
        let page = vec![row("job1", Some(300)), row("job2", Some(200)), row("job3", Some(100))];
        assert_eq!(executive_next_cursor(&page, 3), None);
        assert_eq!(executive_next_cursor(&page, 5), None);
        assert_eq!(executive_next_cursor(&page, 0), None);
        assert_eq!(
            executive_next_cursor(&page, 2),
            Some((200, "job2".to_owned()))
        );
        let unscheduled = vec![row("job1", Some(300)), row("job2", None), row("job3", Some(100))];
        assert_eq!(executive_next_cursor(&unscheduled, 2), None);
    }

    #[test]
    fn executive_evidence_query_of_gates_server_bounds() {
        let query = executive_evidence_query_of("2026-01-01", "2026-01-31", "THB", " scheduled ")
            .expect("valid evidence query");
        assert_eq!(query.search, "scheduled");
        assert_eq!(query.limit, 25);
        assert_eq!(query.cursor, None);
        assert!(executive_evidence_query_of("2026-01-01", "2026-01-31", "thb", "").is_none());
        assert!(executive_evidence_query_of("2026-01-01", "2026-01-31", "THBX", "").is_none());
        assert!(executive_evidence_query_of("2026-02-29", "2026-03-01", "THB", "").is_none());
        assert!(executive_evidence_query_of("2026-01-01", "2027-02-01", "THB", "").is_none());
        assert!(executive_evidence_query_of("2026-01-31", "2026-01-01", "THB", "").is_none());
        assert!(executive_evidence_query_of("", "2026-01-31", "THB", "").is_none());
        assert!(executive_evidence_open_ok(" job1 "));
        assert!(!executive_evidence_open_ok(""));
        assert!(!executive_evidence_open_ok("   "));
        assert!(!executive_evidence_open_ok("job\t1"));
        assert!(!executive_evidence_open_ok(&"x".repeat(201)));
    }

    #[test]
    fn executive_evidence_open_want_clears_cursor_and_gates_id() {
        let mut query = executive_evidence_query_of("2026-01-01", "2026-01-31", "THB", "")
            .expect("valid evidence query");
        query.cursor = Some("page-2".to_owned());
        let (opened, id) = executive_evidence_open_want(&query, " job9 ").expect("open want");
        assert_eq!(id, "job9");
        assert_eq!(opened.cursor, None);
        assert_eq!(opened.from, "2026-01-01");
        assert_eq!(query.cursor.as_deref(), Some("page-2"));
        assert!(executive_evidence_open_want(&query, "").is_none());
        assert!(executive_evidence_open_want(&query, "  ").is_none());
        assert!(executive_evidence_open_want(&query, "job\t9").is_none());
        assert!(executive_evidence_open_want(&query, &"x".repeat(201)).is_none());
    }

    #[test]
    fn executive_evidence_drafts_hold_key_per_intent() {
        let query = executive_evidence_query_of("2026-01-01", "2026-01-31", "THB", "")
            .expect("valid evidence query");
        let search = executive_evidence_search_draft(
            query.clone(),
            None,
            Some("search-key-1".to_owned()),
        )
        .expect("search draft");
        assert_eq!(search.key, "search-key-1");
        let replay = executive_evidence_search_draft(query.clone(), Some(&search), None)
            .expect("search replay reuses held key");
        assert_eq!(replay, search);
        let mut changed = query.clone();
        changed.search = "pump".to_owned();
        assert!(executive_evidence_search_draft(changed.clone(), Some(&search), None).is_none());
        let researched = executive_evidence_search_draft(
            changed,
            Some(&search),
            Some("search-key-2".to_owned()),
        )
        .expect("changed query mints fresh key");
        assert_eq!(researched.key, "search-key-2");
        assert!(executive_evidence_search_draft(query.clone(), None, None).is_none());
        assert!(
            executive_evidence_search_draft(query.clone(), None, Some("  ".to_owned())).is_none()
        );
        let opened = executive_evidence_open_draft(&query, " job9 ", None, Some("open-key-1".to_owned()))
            .expect("open draft");
        assert_eq!(opened.id, "job9");
        assert_eq!(opened.query.cursor, None);
        let replay = executive_evidence_open_draft(&query, "job9", Some(&opened), None)
            .expect("open replay reuses held key");
        assert_eq!(replay, opened);
        let other = executive_evidence_open_draft(
            &query,
            "job10",
            Some(&opened),
            Some("open-key-2".to_owned()),
        )
        .expect("changed record mints fresh key");
        assert_eq!(other.key, "open-key-2");
        assert!(executive_evidence_open_draft(&query, "job10", Some(&opened), None).is_none());
        assert!(executive_evidence_open_draft(&query, "  ", None, Some("open-key-3".to_owned())).is_none());
    }

    #[test]
    fn executive_evidence_rows_render_evidence_facts() {
        let item = executive_evidence_item_row(&ExecutiveEvidenceItem {
            id: "job9".to_owned(),
            label: "job9".to_owned(),
            summary: "completed · 2026-01-01T00:00:00.000 UTC".to_owned(),
            status: "completed".to_owned(),
            version: 7,
            href: "/field-service/job9".to_owned(),
        });
        assert_eq!(item.title, "job9");
        assert!(item.sub.contains("completed"));
        assert_eq!(item.tag, "7");
        let record = executive_evidence_record_row(&ExecutiveEvidenceRecord {
            id: "job9".to_owned(),
            status: "completed".to_owned(),
            scheduled_at: 1_767_225_600_000,
            visit_completed_at: Some(1_767_312_000_000),
            version: 7,
            href: "/field-service/job9".to_owned(),
        });
        assert_eq!(record.title, "job9");
        assert!(record.sub.contains("completed"));
        assert!(record.sub.contains("2026-01-01T00:00:00"));
        assert_eq!(record.tag, "7");
    }

    fn prereq_sample() -> PartsPrerequisites {
        PartsPrerequisites {
            company_id: "co1".to_owned(),
            available: true,
            configured: Some(false),
            context_key: Some(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            ),
            can_create_chart: true,
            can_create_account: true,
            can_create_period: true,
            can_confirm_rate: true,
            charts: vec![crate::port::PartsChart {
                id: "chart-1".to_owned(),
                name: "Main Chart".to_owned(),
                base_currency: "THB".to_owned(),
            }],
            accounts: vec![PartsAccount {
                id: "acct-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1100".to_owned(),
                name: "Receivables".to_owned(),
                category: "asset".to_owned(),
                currency: "THB".to_owned(),
                control_kind: "receivable".to_owned(),
            }],
            periods: vec![PrereqPeriod {
                id: "period-1".to_owned(),
                name: "2026-01".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
                version: 0,
            }],
            rates: vec![PrereqRate {
                id: "fx-1".to_owned(),
                currency: "THB".to_owned(),
                effective_date: "2026-01-01".to_owned(),
                currency_per_usd: "35.5".to_owned(),
                confirmed_at: 1_700_000_000_000,
            }],
            unavailable_reason: None,
        }
    }

    #[test]
    fn prereq_open_gates_follow_server_flags() {
        let prereqs = prereq_sample();
        assert!(prereq_chart_open(&prereqs));
        assert!(prereq_account_open(&prereqs));
        assert!(prereq_period_open(&prereqs));
        assert!(prereq_rate_open(&prereqs));
        let mut denied = prereq_sample();
        denied.available = false;
        denied.context_key = None;
        denied.can_create_chart = false;
        denied.can_create_account = false;
        denied.can_create_period = false;
        denied.can_confirm_rate = false;
        denied.unavailable_reason = Some("authority-required".to_owned());
        assert!(!prereq_chart_open(&denied));
        assert!(!prereq_account_open(&denied));
        assert!(!prereq_period_open(&denied));
        assert!(!prereq_rate_open(&denied));
        let mut rated_only = prereq_sample();
        rated_only.can_create_chart = false;
        rated_only.can_create_account = false;
        rated_only.can_create_period = false;
        assert!(!prereq_chart_open(&rated_only));
        assert!(prereq_rate_open(&rated_only));
    }

    #[test]
    fn settings_read_only_when_every_panel_closed() {
        let mut prereqs = prereq_sample();
        prereqs.available = false;
        prereqs.can_create_chart = false;
        prereqs.can_create_account = false;
        prereqs.can_create_period = false;
        prereqs.can_confirm_rate = false;
        let mut setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: false,
            schema_available: false,
            configured: Some(true),
            source_ready: true,
            version: Some(1),
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            approved_sales_defaults: None,
            unavailable_reason: Some("authority-required".to_owned()),
        };
        let mut ws = count_workspace();
        ws.available = false;
        assert!(settings_read_only(&prereqs, &setup, &ws));
        prereqs.available = true;
        prereqs.can_confirm_rate = true;
        assert!(!settings_read_only(&prereqs, &setup, &ws));
        prereqs.available = false;
        prereqs.can_confirm_rate = false;
        setup.available = true;
        setup.can_configure = true;
        setup.configured = Some(false);
        setup.context_key = Some("ctx-1".to_owned());
        assert!(!settings_read_only(&prereqs, &setup, &ws));
        setup.available = false;
        ws.available = true;
        assert!(!settings_read_only(&prereqs, &setup, &ws));
    }

    #[test]
    fn settings_notices_surface_denied_reasons() {
        assert_eq!(
            prereq_unavailable_text(Some("authority-required")),
            "Finance references require current Company Finance authority; rate confirmation uses its original approver. Stock roles continue without reading Finance references."
        );
        assert_eq!(
            prereq_unavailable_text(Some("purchase-required")),
            parts_unavailable_text(Some("purchase-required"))
        );
        let mut ws = count_workspace();
        assert_eq!(
            initial_notice_text(&ws),
            Some(initial_unavailable_text(Some("selection-required")))
        );
        ws.unavailable_reason = Some("schema-required".to_owned());
        assert!(initial_notice_text(&ws).is_some());
        ws.unavailable_reason = Some("stock-authority-required".to_owned());
        assert_eq!(initial_notice_text(&ws), None);
        ws.unavailable_reason = None;
        assert_eq!(initial_notice_text(&ws), None);
        let mut setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: true,
            schema_available: true,
            configured: Some(true),
            source_ready: false,
            version: Some(1),
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            approved_sales_defaults: None,
            unavailable_reason: Some("sales-defaults-required".to_owned()),
        };
        assert!(parts_existing_pending(&setup));
        setup.source_ready = true;
        assert!(!parts_existing_pending(&setup));
        setup.configured = Some(false);
        setup.source_ready = false;
        assert!(!parts_existing_pending(&setup));
    }

    #[test]
    fn prereq_draft_rules_mirror_server_validation() {
        let prereqs = prereq_sample();
        assert!(prereq_chart_ok("Main Chart", "thb", ""));
        assert!(prereq_chart_ok("Main Chart", "THB", "GAAP"));
        assert!(!prereq_chart_ok("", "THB", ""));
        assert!(!prereq_chart_ok("Main Chart", "TH", ""));
        assert!(!prereq_chart_ok("Main Chart", "T1B", ""));
        assert!(!prereq_chart_ok("Main Chart", "THB", &"x".repeat(41)));
        assert!(prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "", "", "receivable"
        ));
        assert!(prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "acct-0", "usd", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-x", "1100", "Receivables", "asset", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "", "Receivables", "asset", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "bogus", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "", "", "bogus"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "", "", ""
        ));
        assert!(prereq_period_ok("2026-01", "2026-01-01", "2026-01-31"));
        assert!(!prereq_period_ok("2026-01", "2026-02-01", "2026-01-01"));
        assert!(!prereq_period_ok("2026-02", "2023-02-29", "2023-03-01"));
        assert!(prereq_rate_ok("THB", "2026-01-01", "35.5", ""));
        assert!(prereq_rate_ok("THB", "2026-01-01", "0.0000001", "note"));
        assert!(!prereq_rate_ok("USD", "2026-01-01", "1", ""));
        assert!(!prereq_rate_ok("thb", "2026-01-01", "35", ""));
        assert!(!prereq_rate_ok("THB", "2026-01-01", "0", ""));
        assert!(!prereq_rate_ok("THB", "2026-13-01", "35", ""));
    }

    #[test]
    fn prereq_account_control_flag_derives_from_kind() {
        assert!(prereq_account_is_control("receivable"));
        assert!(prereq_account_is_control("payable"));
        assert!(prereq_account_is_control("bank"));
        assert!(!prereq_account_is_control("none"));
        assert!(!prereq_account_is_control(" none "));
    }

    #[test]
    fn prereq_rows_and_replay_held_follow_context() {
        let prereqs = prereq_sample();
        let chart = prereq_chart_row(&prereqs.charts[0]);
        assert_eq!(chart.title, "Main Chart");
        assert_eq!(chart.sub, "THB");
        let account = prereq_account_row(&prereqs.accounts[0]);
        assert!(account.sub.contains("1100"));
        assert!(account.sub.contains("receivable"));
        assert_eq!(account.tag, "chart-1");
        let period = prereq_period_row(&prereqs.periods[0]);
        assert!(period.sub.contains("2026-01-01"));
        assert_eq!(period.tag, "open · v0");
        let rate = prereq_rate_row(&prereqs.rates[0]);
        assert_eq!(rate.title, "THB");
        assert!(rate.sub.contains("35.5 per USD"));
        let err = ServiceError::Unavailable("down".to_owned());
        let chart_draft = PrereqChartDraft {
            context_key: "ctx-1".to_owned(),
            name: "Main Chart".to_owned(),
            base_currency: "THB".to_owned(),
            accounting_basis: None,
            key: "k1".to_owned(),
        };
        assert!(prereq_chart_replay_held(Some(&chart_draft), "ctx-1", Some(&err)));
        assert!(!prereq_chart_replay_held(Some(&chart_draft), "ctx-2", Some(&err)));
        assert!(!prereq_chart_replay_held(
            Some(&chart_draft),
            "ctx-1",
            Some(&ServiceError::Forbidden)
        ));
        let account_draft = PrereqAccountDraft {
            context_key: "ctx-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1100".to_owned(),
            name: "Receivables".to_owned(),
            category: "asset".to_owned(),
            parent_id: None,
            currency: None,
            is_control: false,
            control_kind: "none".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(prereq_account_replay_held(
            Some(&account_draft),
            "ctx-1",
            Some(&err)
        ));
        let period_draft = PrereqPeriodDraft {
            context_key: "ctx-1".to_owned(),
            name: "2026-01".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(prereq_period_replay_held(
            Some(&period_draft),
            "ctx-1",
            Some(&err)
        ));
        let rate_draft = PrereqRateDraft {
            context_key: "ctx-1".to_owned(),
            currency: "THB".to_owned(),
            effective_date: "2026-01-01".to_owned(),
            currency_per_usd: "35.5".to_owned(),
            note: None,
            key: "k4".to_owned(),
        };
        assert!(!prereq_rate_replay_held(None, "ctx-1", Some(&err)));
        assert!(prereq_rate_replay_held(
            Some(&rate_draft),
            "ctx-1",
            Some(&err)
        ));
    }

    #[test]
    fn prereq_replay_locks_block_duplicates_and_stale_chart_selection() {
        let prereqs = prereq_sample();
        let err = ServiceError::Unavailable("down".to_owned());
        let chart_want = PrereqWant::Chart(PrereqChartDraft {
            context_key: "ctx-1".to_owned(),
            name: "Main Chart".to_owned(),
            base_currency: "THB".to_owned(),
            accounting_basis: None,
            key: "k1".to_owned(),
        });
        assert_eq!(
            prereq_replay_locks(Some(&chart_want), "ctx-1", Some(&err), &prereqs.charts),
            [true, false, false, false]
        );
        assert_eq!(
            prereq_replay_locks(Some(&chart_want), "ctx-2", Some(&err), &prereqs.charts),
            [false; 4]
        );
        assert_eq!(
            prereq_replay_locks(
                Some(&chart_want),
                "ctx-1",
                Some(&ServiceError::Forbidden),
                &prereqs.charts
            ),
            [false; 4]
        );
        let account_want = PrereqWant::Account(PrereqAccountDraft {
            context_key: "ctx-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1100".to_owned(),
            name: "Receivables".to_owned(),
            category: "asset".to_owned(),
            parent_id: None,
            currency: None,
            is_control: false,
            control_kind: "none".to_owned(),
            key: "k2".to_owned(),
        });
        assert_eq!(
            prereq_replay_locks(Some(&account_want), "ctx-1", Some(&err), &prereqs.charts),
            [false, true, false, false]
        );
        assert_eq!(
            prereq_replay_locks(Some(&account_want), "ctx-1", Some(&err), &[]),
            [false; 4]
        );
        assert_eq!(
            prereq_replay_locks(None, "ctx-1", Some(&err), &prereqs.charts),
            [false; 4]
        );
    }

    fn visit_link(link_state: &str, source_state: Option<&str>) -> VisitLink {
        VisitLink {
            id: "link-1".to_owned(),
            source_id: Some("src-1".to_owned()),
            filename: "site.jpg".to_owned(),
            media_type: "image/jpeg".to_owned(),
            bytes: Some(12),
            source_state: source_state.map(str::to_owned),
            link_state: link_state.to_owned(),
            caption: None,
            preview_available: true,
            created_at: 1_700_000_000_000,
            expires_at: 1_700_001_000_000,
            bound_at: None,
        }
    }

    fn visit_set(id: &str, state: &str, version: i64, links: Vec<VisitLink>) -> VisitSet {
        VisitSet {
            id: id.to_owned(),
            target_id: "job1".to_owned(),
            purpose_key: "site_photo".to_owned(),
            expected_target_version: version,
            required_count: 0,
            max_files: 10,
            state: state.to_owned(),
            links,
        }
    }

    #[test]
    fn visit_purpose_wire_labels_and_pdf_rules() {
        for purpose in VisitPurpose::ALL {
            assert_eq!(visit_purpose_of(purpose.wire()), Some(purpose));
            assert!(!purpose.label().is_empty());
            assert!(!purpose.description().is_empty());
        }
        assert_eq!(visit_purpose_of("unknown"), None);
        assert!(!VisitPurpose::SitePhoto.allows_pdf());
        assert!(VisitPurpose::ExceptionEvidence.allows_pdf());
    }

    #[test]
    fn visit_current_set_prefers_draft_at_version_and_history_is_bound() {
        let page = VisitFilesPage {
            available: true,
            items: vec![
                visit_set("set-old", "bound", 2, vec![visit_link("bound", Some("available"))]),
                visit_set("set-draft", "draft", 3, vec![]),
                visit_set("set-bound3", "bound", 3, vec![visit_link("bound", Some("available"))]),
            ],
        };
        assert_eq!(
            visit_current_set(&page, 3).map(|set| set.id),
            Some("set-draft".to_owned())
        );
        let history = visit_history_sets(&page, 3);
        assert_eq!(
            history.iter().map(|set| set.id.as_str()).collect::<Vec<_>>(),
            vec!["set-old", "set-bound3"]
        );
        let bound_only = VisitFilesPage {
            available: true,
            items: vec![visit_set("set-b", "bound", 3, vec![])],
        };
        assert_eq!(
            visit_current_set(&bound_only, 3).map(|set| set.id),
            Some("set-b".to_owned())
        );
        assert_eq!(visit_current_set(&bound_only, 9), None);
    }

    #[test]
    fn visit_bind_open_requires_ready_draft_links() {
        let ready = VisitFilesPage {
            available: true,
            items: vec![visit_set(
                "set-1",
                "draft",
                3,
                vec![visit_link("draft", Some("available"))],
            )],
        };
        assert!(visit_bind_open(&ready, 3));
        assert!(!visit_bind_open(&ready, 4));
        let scanning = VisitFilesPage {
            available: true,
            items: vec![visit_set(
                "set-1",
                "draft",
                3,
                vec![visit_link("draft", Some("scanning"))],
            )],
        };
        assert!(!visit_bind_open(&scanning, 3));
        let bound = VisitFilesPage {
            available: true,
            items: vec![visit_set(
                "set-1",
                "bound",
                3,
                vec![visit_link("bound", Some("available"))],
            )],
        };
        assert!(!visit_bind_open(&bound, 3));
        let mut required = ready.clone();
        required.items[0].required_count = 2;
        assert!(!visit_bind_open(&required, 3));
    }

    #[test]
    fn visit_add_caption_and_withdraw_gates_match_server() {
        assert!(visit_add_open(true, "in_visit"));
        assert!(visit_add_open(true, "open"));
        assert!(!visit_add_open(true, "billed"));
        assert!(!visit_add_open(true, "cancelled"));
        assert!(!visit_add_open(false, "in_visit"));
        assert!(visit_caption_ok(""));
        assert!(visit_caption_ok(&"a".repeat(1000)));
        assert!(!visit_caption_ok(&"a".repeat(1001)));
        assert!(!visit_withdraw_ok("ab"));
        assert!(visit_withdraw_ok("  abc  "));
        assert!(!visit_withdraw_ok(&"a".repeat(3001)));
    }

    #[test]
    fn visit_link_row_and_size_text() {
        let link = visit_link("draft", Some("available"));
        assert_eq!(visit_link_state_text(&link), "Available");
        let row = visit_link_row(&link);
        assert_eq!(row.title, "site.jpg");
        assert_eq!(row.tag, "draft");
        assert!(row.sub.contains("image/jpeg"));
        assert!(row.sub.contains("12 B"));
        assert_eq!(visit_link_state_text(&visit_link("bound", Some("available"))), "Bound");
        assert_eq!(visit_link_state_text(&visit_link("draft", Some("scanning"))), "scanning");
        assert_eq!(visit_size_text(None), "—");
        assert_eq!(visit_size_text(Some(512)), "512 B");
        assert_eq!(visit_size_text(Some(2048)), "2 KB");
        assert_eq!(visit_size_text(Some(2 * 1024 * 1024)), "2.0 MB");
    }

    #[test]
    fn visit_file_download_gate_covers_ready_states() {
        assert!(visit_file_download_ok(&visit_link("draft", Some("available"))));
        assert!(visit_file_download_ok(&visit_link("bound", Some("available"))));
        assert!(!visit_file_download_ok(&visit_link("draft", Some("scanning"))));
        assert!(!visit_file_download_ok(&visit_link("draft", Some("quarantined"))));
        assert!(!visit_file_download_ok(&visit_link("withdrawn", Some("available"))));
        assert!(!visit_file_download_ok(&visit_link("expired", Some("available"))));
        assert!(!visit_file_download_ok(&visit_link("draft", None)));
        let mut blank = visit_link("draft", Some("available"));
        blank.id = "  ".to_owned();
        assert!(!visit_file_download_ok(&blank));
        let mut missing = visit_link("bound", Some("available"));
        missing.bytes = None;
        assert!(!visit_file_download_ok(&missing));
        missing.bytes = Some(12);
        missing.source_id = None;
        assert!(!visit_file_download_ok(&missing));
        let source = include_str!("visits.rs");
        assert!(source.contains("port.visit_file_href(&link.id, false)"));
    }

    #[test]
    fn visit_replay_held_only_for_retryable_same_action() {
        let err = ServiceError::Unavailable("saved but unconfirmed".to_owned());
        let file = UploadFile::new("site.jpg".to_owned(), "image/jpeg".to_owned(), b"bytes".to_vec())
            .expect("visit file");
        let add = VisitAddDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            file,
            caption: None,
            key: "k1".to_owned(),
        };
        assert!(visit_add_replay_held(Some(&add), "job1", VisitPurpose::SitePhoto, Some(&err)));
        assert!(!visit_add_replay_held(
            Some(&add),
            "job1",
            VisitPurpose::TechnicianReport,
            Some(&err)
        ));
        assert!(!visit_add_replay_held(
            Some(&add),
            "job1",
            VisitPurpose::SitePhoto,
            Some(&ServiceError::Forbidden)
        ));
        let bind = VisitBindDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            set_id: "set-1".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(visit_bind_replay_held(Some(&bind), "set-1", Some(&err)));
        assert!(!visit_bind_replay_held(Some(&bind), "set-2", Some(&err)));
        let withdraw = VisitWithdrawDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            link_id: "link-1".to_owned(),
            reason: "Wrong site photo".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(visit_withdraw_replay_held(Some(&withdraw), "link-1", Some(&err)));
        assert!(!visit_withdraw_replay_held(None, "link-1", Some(&err)));
    }

    #[test]
    fn visit_purpose_change_blocked_while_any_file_write_awaits_confirmation() {
        let err = ServiceError::Unavailable(
            "Saved, but the visit files could not be re-read. Refresh the job.".to_owned(),
        );
        let file = UploadFile::new("site.jpg".to_owned(), "image/jpeg".to_owned(), b"bytes".to_vec())
            .expect("visit file");
        let add = VisitAddDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            file,
            caption: None,
            key: "k1".to_owned(),
        };
        let locked_add =
            visit_add_replay_held(Some(&add), "job1", VisitPurpose::SitePhoto, Some(&err));
        assert!(locked_add);
        assert!(visit_purpose_change_locked(
            locked_add, false, false, false, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, true, false, false, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, true, false, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, false, true, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, false, false, true, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, false, false, false, true
        ));
        assert!(!visit_purpose_change_locked(
            false, false, false, false, false, false
        ));
        let rejected_add = visit_add_replay_held(
            Some(&add),
            "job1",
            VisitPurpose::SitePhoto,
            Some(&ServiceError::Forbidden),
        );
        assert!(!rejected_add);
        assert!(!visit_purpose_change_locked(
            rejected_add, false, false, false, false, false
        ));
        let source = concat!(include_str!("jobs.rs"), include_str!("agreements.rs"), include_str!("parts.rs"), include_str!("initial.rs"), include_str!("issue.rs"), include_str!("visits.rs"), include_str!("exceptions.rs"));
        assert_eq!(
            source.matches(concat!("disabled: purpose_", "locked,")).count(),
            7
        );
        assert_eq!(
            source.matches(concat!("if purpose_", "locked {")).count(),
            3
        );
        assert_eq!(
            source
                .matches(concat!(
                    "disabled: saving_withdraw || locked_",
                    "withdraw,"
                ))
                .count(),
            3
        );
        assert!(source.contains(
            "    let purpose_locked = visit_purpose_change_locked(\n        locked_add,\n        locked_bind,\n        locked_withdraw,\n        saving_add,\n        saving_bind,\n        saving_withdraw,\n    );"
        ));
    }

    use crate::port::{CollabPage, Fut};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Denied(Arc<AtomicUsize>);

    impl Denied {
        fn hit(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl ServicePort for Denied {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }
    }

    fn denied_err() -> ServiceError {
        ServiceError::Unavailable("denied".to_owned())
    }

    #[derive(Clone, PartialEq, Props)]
    struct DeniedProps {
        port: SvcPort,
        holding_slug: String,
        id: String,
        section: String,
    }

    fn denied_root(props: DeniedProps) -> Element {
        JobRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    #[test]
    fn job_record_section_selection_and_denied_state() {
        use dioxus::dioxus_vdom::Mutation;

        assert!(job_record_section_supported("overview"));
        assert!(!job_record_section_supported("parts"));
        assert!(!job_record_section_supported("history"));
        assert!(!job_record_section_supported(""));
        assert!(!job_record_section_supported("Overview"));
        assert_eq!(job_record_section_or_default(None), Some("overview"));
        assert_eq!(
            job_record_section_or_default(Some("overview")),
            Some("overview")
        );
        assert_eq!(job_record_section_or_default(Some("parts")), None);
        assert_eq!(job_record_section_or_default(Some("")), None);
        let calls = Arc::new(AtomicUsize::new(0));
        for section in ["parts", "history", ""] {
            let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
            let props = DeniedProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
                id: "job1".to_owned(),
                section: section.to_owned(),
            };
            let mut dom = VirtualDom::new_with_props(denied_root, props);
            let mutations = dom.rebuild_to_vec();
            let texts: Vec<String> = mutations
                .edits
                .iter()
                .filter_map(|edit| match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        Some(value.clone())
                    }
                    _ => None,
                })
                .collect();
            assert!(
                texts.iter().any(|text| text.contains("Job not found")),
                "denied section {section:?} rendered {texts:?}"
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn record_link_of_resolves_job_detail_and_exception_links() {
        let job = Some(RecordLink::Job {
            id: "job1".to_owned(),
            section: "overview",
        });
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/job1", "acme"),
            job
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/@record/services/field-service/job1/overview",
                "acme"
            ),
            job
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/job1/overview?tab=visits#top",
                "acme"
            ),
            job
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/operations/exc1",
                "acme"
            ),
            Some(RecordLink::Exception("exc1".to_owned()))
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/@record/services/field-service/operations/exc1",
                "acme"
            ),
            None
        );
        assert_eq!(
            record_link_of("/holdings/other/services/field-service/job1", "acme"),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/job1/parts", "acme"),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/settings", "acme"),
            None
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/job%31",
                "acme"
            ),
            None
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/operations",
                "acme"
            ),
            None
        );
        assert_eq!(record_link_of("/field-service/job1", "acme"), None);
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/job1", ""),
            None
        );
    }

    #[test]
    fn customer_timeline_href_links_only_scoped_customer_ids() {
        assert_eq!(
            customer_timeline_href("acme", "party1").as_deref(),
            Some("/holdings/acme/customers-sales/customers/directory/party1/history")
        );
        for bad in ["", " party1", "party1 ", "a/b", "a?b", "a#b", "a:b", ".", ".."] {
            assert_eq!(customer_timeline_href("acme", bad), None, "{bad:?}");
        }
        for bad_slug in ["", " acme", "a/b", "a?b"] {
            assert_eq!(
                customer_timeline_href(bad_slug, "party1"),
                None,
                "{bad_slug:?}"
            );
        }
    }

    #[test]
    fn job_record_section_overview_fetches_detail() {
        use dioxus::dioxus_vdom::Mutation;
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
        let props = DeniedProps {
            port: SvcPort(port),
            holding_slug: "acme".to_owned(),
            id: "job1".to_owned(),
            section: "overview".to_owned(),
        };
        let mut dom = VirtualDom::new_with_props(denied_root, props);
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "overview section without fetch rendered {texts:?}"
        );
        assert!(calls.load(Ordering::SeqCst) > 0);
    }

    #[derive(Clone, PartialEq, Props)]
    struct HomeProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn home_root(props: HomeProps) -> Element {
        ServiceHome(props.port.0, props.holding_slug)
    }

    #[test]
    fn service_home_failed_loads_offer_retry_without_false_zeroes() {
        use dioxus::dioxus_vdom::Mutation;
        let empty_jobs = JobPage {
            items: Vec::new(),
        };
        assert_eq!(
            home_queue(Some(&Ok(empty_jobs)))[0],
            ("0".to_owned(), "Open jobs".to_owned())
        );
        assert_eq!(home_queue(Some(&Err(ServiceError::Forbidden)))[0].0, "!");
        assert_eq!(home_queue(None)[0].0, "…");
        let jobs_error = Err(denied_err());
        let (jobs_failed, exceptions_failed) = home_failed(Some(&jobs_error), None);
        assert_eq!(jobs_failed, Some(&ServiceError::Unavailable("denied".to_owned())));
        assert_eq!(exceptions_failed, None);
        let port: Arc<dyn ServicePort> = Arc::new(Denied(Arc::new(AtomicUsize::new(0))));
        let mut dom = VirtualDom::new_with_props(
            home_root,
            HomeProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "home without retry rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "home without error rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "First page"),
            "home claimed a loaded page {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "0"),
            "home showed false zeroes {texts:?}"
        );
    }

    #[test]
    fn exception_summary_counts_active_and_awaiting_review() {
        fn exc(status: &str) -> Exception {
            Exception {
                id: format!("exc-{status}"),
                title: "Missed visit".to_owned(),
                issue: "No answer".to_owned(),
                status: status.to_owned(),
                priority: "normal".to_owned(),
                area: "field".to_owned(),
                source_id: "job1".to_owned(),
                version: 1,
                resolved_by: None,
            }
        }
        let page = ExceptionPage {
            items: vec![
                exc("open"),
                exc("awaiting_review"),
                exc("escalated"),
                exc("closed"),
                exc("cancelled"),
            ],
        };
        assert_eq!(exception_summary(&page), (3, 1));
        assert_eq!(
            exception_summary_line(&page),
            "3 active · 1 awaiting independent review"
        );
        assert_eq!(
            exception_summary_line(&ExceptionPage { items: Vec::new() }),
            "0 active · 0 awaiting independent review"
        );
    }

    #[derive(Clone, PartialEq, Props)]
    struct ExceptionsProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn exceptions_root(props: ExceptionsProps) -> Element {
        ExceptionList(props.port.0, props.holding_slug)
    }

    #[test]
    fn exception_list_denied_shows_error_without_rows_or_summary() {
        use dioxus::dioxus_vdom::Mutation;
        let port: Arc<dyn ServicePort> = Arc::new(Denied(Arc::new(AtomicUsize::new(0))));
        let mut dom = VirtualDom::new_with_props(
            exceptions_root,
            ExceptionsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "exceptions without error rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "exceptions without retry rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("awaiting independent review")),
            "exceptions showed a summary while denied {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("No exceptions yet")),
            "exceptions claimed an empty loaded page while denied {texts:?}"
        );
    }

    struct SettingsDenied(Arc<AtomicUsize>);

    impl ServicePort for SettingsDenied {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_parts_prerequisites<'a>(&'a self) -> Fut<'a, PartsPrerequisites> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_initial_count<'a>(
            &'a self,
            _warehouse_id: Option<&'a str>,
            _product_id: Option<&'a str>,
            _count_date: Option<&'a str>,
        ) -> Fut<'a, InitialCountWorkspace> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SettingsProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn settings_root(props: SettingsProps) -> Element {
        ServiceSettingsScreen(props.port.0, props.holding_slug)
    }

    #[test]
    fn service_settings_denied_shows_error_without_settings_values() {
        use dioxus::dioxus_vdom::Mutation;
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(SettingsDenied(calls.clone()));
        let mut dom = VirtualDom::new_with_props(
            settings_root,
            SettingsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            calls.load(Ordering::SeqCst) >= 3,
            "settings loads not attempted, calls {}",
            calls.load(Ordering::SeqCst)
        );
        assert!(
            texts.iter().any(|text| text.contains("No permission")),
            "settings without permission notice rendered {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("don't have permission")),
            "settings without denial rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "settings without retry rendered {texts:?}"
        );
        for leaked in [
            "Saved mapping",
            "Independently approved Sales defaults",
            "Create chart",
            "Create account",
            "Create period",
            "Confirm rate",
            "Save parts mapping",
            "Confirm existing mapping",
            "Record counted quantity",
            "Create warehouse",
            "Create stock item",
            "View only",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "settings leaked {leaked:?} while denied {texts:?}"
            );
        }
    }

    struct SettingsPopulated {
        setup: PartsSetup,
        prereqs: PartsPrerequisites,
        ws: InitialCountWorkspace,
    }

    impl ServicePort for SettingsPopulated {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
            Box::pin(async move { Ok(self.setup.clone()) })
        }

        fn get_parts_prerequisites<'a>(&'a self) -> Fut<'a, PartsPrerequisites> {
            Box::pin(async move { Ok(self.prereqs.clone()) })
        }

        fn get_initial_count<'a>(
            &'a self,
            _warehouse_id: Option<&'a str>,
            _product_id: Option<&'a str>,
            _count_date: Option<&'a str>,
        ) -> Fut<'a, InitialCountWorkspace> {
            Box::pin(async move { Ok(self.ws.clone()) })
        }
    }

    fn settings_texts(port: Arc<dyn ServicePort>) -> Vec<String> {
        use dioxus::dioxus_vdom::Mutation;
        let mut dom = VirtualDom::new_with_props(
            settings_root,
            SettingsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        texts
    }

    #[test]
    fn service_settings_unavailable_hides_populated_values() {
        use crate::port::{ApprovedDefaults, SalesIdentity};
        let account = PartsAccount {
            id: "acct-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1100".to_owned(),
            name: "Hidden Receivables".to_owned(),
            category: "asset".to_owned(),
            currency: "THB".to_owned(),
            control_kind: "receivable".to_owned(),
        };
        let mapping = PartsMapping {
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acct-1".to_owned(),
            payable_account_id: "acct-1".to_owned(),
            revenue_account_id: "acct-1".to_owned(),
            inventory_account_id: "acct-1".to_owned(),
            clearing_account_id: "acct-1".to_owned(),
            cogs_account_id: "acct-1".to_owned(),
            input_tax_account_id: "acct-1".to_owned(),
            output_tax_account_id: "acct-1".to_owned(),
            cash_account_id: "acct-1".to_owned(),
        };
        let setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: true,
            schema_available: true,
            configured: Some(true),
            source_ready: true,
            version: Some(1),
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: Some(mapping),
            charts: vec![crate::port::PartsChart {
                id: "chart-1".to_owned(),
                name: "Hidden Chart".to_owned(),
                base_currency: "THB".to_owned(),
            }],
            accounts: vec![account],
            expected_sales_defaults: Some(SalesIdentity {
                id: "sales-hidden-1".to_owned(),
                version: 1,
            }),
            approved_sales_defaults: Some(ApprovedDefaults {
                id: "sales-hidden-1".to_owned(),
                version: 1,
                chart_id: "chart-1".to_owned(),
                currency: "THB".to_owned(),
                receivable_account_id: "acct-1".to_owned(),
                revenue_account_id: "acct-1".to_owned(),
                tax_account_id: Some("acct-1".to_owned()),
            }),
            unavailable_reason: None,
        };
        let mut prereqs = prereq_sample();
        prereqs.charts[0].name = "Hidden Chart".to_owned();
        prereqs.accounts[0].name = "Hidden Account".to_owned();
        prereqs.periods[0].name = "Hidden Period".to_owned();
        let ws = count_workspace();
        let shown: Arc<dyn ServicePort> = Arc::new(SettingsPopulated {
            setup: setup.clone(),
            prereqs: prereqs.clone(),
            ws: ws.clone(),
        });
        let texts = settings_texts(shown);
        for wanted in ["Saved mapping", "Hidden Receivables", "Hidden Chart"] {
            assert!(
                texts.iter().any(|text| text.contains(wanted)),
                "settings hid {wanted:?} while available {texts:?}"
            );
        }
        let mut denied_setup = setup;
        denied_setup.available = false;
        denied_setup.unavailable_reason = Some("authority-required".to_owned());
        let mut denied_prereqs = prereqs;
        denied_prereqs.available = false;
        denied_prereqs.can_create_chart = false;
        denied_prereqs.can_create_account = false;
        denied_prereqs.can_create_period = false;
        denied_prereqs.can_confirm_rate = false;
        denied_prereqs.context_key = None;
        denied_prereqs.unavailable_reason = Some("authority-required".to_owned());
        let denied: Arc<dyn ServicePort> = Arc::new(SettingsPopulated {
            setup: denied_setup,
            prereqs: denied_prereqs,
            ws,
        });
        let texts = settings_texts(denied);
        assert!(
            texts.iter().any(|text| text.contains("View only")),
            "settings without view-only notice rendered {texts:?}"
        );
        for leaked in [
            "Saved mapping",
            "Independently approved Sales defaults",
            "Hidden Chart",
            "Hidden Receivables",
            "Hidden Account",
            "Hidden Period",
            "sales-hidden-1",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "settings leaked {leaked:?} while unavailable {texts:?}"
            );
        }
    }

    #[test]
    fn initial_record_hides_stock_master_creation() {
        let mut ws = count_workspace();
        ws.can_create_warehouse = true;
        ws.can_create_product = true;
        ws.record = Some(InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "12.500".to_owned(),
            counted_value: "12500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        });
        let setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: false,
            schema_available: false,
            configured: None,
            source_ready: false,
            version: None,
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            approved_sales_defaults: None,
            unavailable_reason: Some("authority-required".to_owned()),
        };
        let port: Arc<dyn ServicePort> = Arc::new(SettingsPopulated {
            setup,
            prereqs: prereq_sample(),
            ws,
        });
        let texts = settings_texts(port);
        assert!(
            texts.iter().any(|text| text.contains("CNT-1")),
            "settings hid the existing count record {texts:?}"
        );
        for leaked in [
            "Create warehouse",
            "Create stock item",
            "Warehouse or stock item missing?",
            "Record counted quantity",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "settings offered {leaked:?} for an existing count {texts:?}"
            );
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct JobsProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn jobs_root(props: JobsProps) -> Element {
        JobList(props.port.0, props.holding_slug)
    }

    #[test]
    fn job_list_denied_shows_error_without_rows_or_empty_state() {
        use dioxus::dioxus_vdom::Mutation;
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
        let mut dom = VirtualDom::new_with_props(
            jobs_root,
            JobsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            calls.load(Ordering::SeqCst) > 0,
            "jobs loads not attempted, calls {}",
            calls.load(Ordering::SeqCst)
        );
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "jobs without error rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "jobs without retry rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("No jobs yet")),
            "jobs claimed an empty loaded page while denied {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("No jobs match your search")),
            "jobs claimed a filtered page while denied {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("of 0 jobs")),
            "jobs showed a count while denied {texts:?}"
        );
    }

    #[derive(Clone, PartialEq, Props)]
    struct CollabProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn collab_root(props: CollabProps) -> Element {
        CollaborationList(props.port.0, props.holding_slug)
    }

    fn collab_texts(port: Arc<dyn ServicePort>) -> Vec<String> {
        use dioxus::dioxus_vdom::Mutation;
        let mut dom = VirtualDom::new_with_props(
            collab_root,
            CollabProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        texts
    }

    #[test]
    fn collaboration_list_denied_shows_error_without_forms_or_empty_states() {
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
        let texts = collab_texts(port);
        assert!(
            calls.load(Ordering::SeqCst) > 0,
            "collaboration loads not attempted, calls {}",
            calls.load(Ordering::SeqCst)
        );
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "collaboration without error rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "collaboration without retry rendered {texts:?}"
        );
        for leaked in [
            "No links yet",
            "No action cards yet",
            "Link records",
            "Create link",
            "Create action card",
            "View only",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "collaboration leaked {leaked:?} while denied {texts:?}"
            );
        }
    }

    struct CollabReadOnly;

    impl ServicePort for CollabReadOnly {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            Box::pin(async move {
                Ok(CollabPage {
                    relations: vec![Relation {
                        id: "rel1".to_owned(),
                        source_type: "field_service_order".to_owned(),
                        source_id: "job1".to_owned(),
                        target_type: "support_ticket".to_owned(),
                        target_id: "t1".to_owned(),
                        relation: "related".to_owned(),
                        status: "active".to_owned(),
                        version: 1,
                    }],
                    cards: vec![card("open", true)],
                    people: vec![Person {
                        id: "tech1".to_owned(),
                        name: "Tech One".to_owned(),
                    }],
                    can_write: false,
                    can_review: false,
                })
            })
        }
    }

    #[test]
    fn collaboration_list_read_only_shows_view_only_without_submit_forms() {
        let port: Arc<dyn ServicePort> = Arc::new(CollabReadOnly);
        let texts = collab_texts(port);
        assert!(
            texts.iter().any(|text| text.contains(
                "field_service_order · job1 · related · support_ticket · t1"
            )),
            "collaboration hid loaded relations while read-only {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("View only")),
            "collaboration without view-only notice rendered {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("You do not have write access")),
            "collaboration without denial reason rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("Create link")),
            "collaboration offered a write submit while read-only {texts:?}"
        );
    }
}
