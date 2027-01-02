use crate::port::{OfferAction, OfferReceipt, RecruitError};
pub use crate::applications::{ApplicationCreateDraft, ApplicationCreateHandlers, ApplicationList, ApplicationRecord, ApplicationRecordPane, ApplicationRecordPaneSection, ApplicationRecordSection, CandidatePipeline, ChangeDraft, ChangeHandlers, application_change_key, application_create_key, application_create_ok, application_doc_context, application_doc_context_error, application_event_line, application_handoff_id, application_record_section_ok, application_row, application_rows, application_view, can_create_application, change_ok, change_submit_ok};
pub use crate::candidates::{CandidateCreateDraft, CandidateCreateHandlers, CandidateRecord, CandidateRecordPane, CandidateRecordPaneSection, CandidateRecordSection, active_candidates, can_create_candidate, candidate_create_key, candidate_draft_ok, candidate_record_section_is_index, candidate_record_section_ok, candidate_row, candidate_rows, candidate_view, email_ok, open_requisitions};
pub use crate::documents::{CANDIDATE_DOCUMENT_DESCRIPTIONS, CANDIDATE_DOCUMENT_LABELS, DocumentAddDraft, DocumentBindDraft, DocumentKind, DocumentSection, OFFER_DOCUMENT_DESCRIPTION, can_bind_document_set, can_manage_candidate_documents, can_manage_offer_documents, can_read_candidate_documents, can_read_offer_documents, candidate_document_description, candidate_document_label, candidate_document_visibility, document_active, document_add_key, document_bind_key, document_download_ok, document_lines, document_preview_ok, plan_document_add, plan_document_bind};
pub use crate::hire::{HIRE_DELIVERY_NOTICE, HireConsumeDraft, HireConsumeForm, HireHandoffQueue, HireHandoffRecord, HireHandoffRecordPane, HireHandoffRecordPaneSection, HireHandoffRecordSection, HirePayGroupDraft, HirePayGroupForm, HireWorkspaceActions, can_consume_hire_handoff, can_create_hire_pay_group, embedded_handoff_denied, handoff_line, handoff_status_label, hire_consume_key, hire_delivery_notice, hire_handoff_consumed_label, hire_handoff_record_section_ok, hire_handoff_row, hire_handoff_rows, hire_handoff_view, hire_pay_group_key, hire_pay_group_row, hire_person_row, hire_purchase_allows, hire_workspace_view, plan_hire_consume, plan_hire_pay_group_create};
pub use crate::home::{RecruitHome, home_application_candidate, home_application_rows};
pub use crate::offers::{OfferChangeDraft, OfferChangeHandlers, OfferCreateDraft, OfferHandlers, can_draft_offer, legal_offer_actions, offer_action_label, offer_change_error_for, offer_change_key, offer_change_ok, offer_change_saved_for, offer_create_key, offer_draft_ok, offer_error_for, offer_saved_for, offer_status_label};
pub use crate::pipeline::{filter_applications, pipeline_jobs, stage_counts};
pub use crate::privacy::{CandidatePrivacyRecord, CandidatePrivacyRecordPane, CandidatePrivacyRecordPaneSection, CandidatePrivacyRecordSection, PrivacyChangeDraft, PrivacyChangeHandlers, candidate_privacy_record_section_ok, candidate_privacy_view, legal_privacy_actions, privacy_action_label, privacy_action_note, privacy_action_of, privacy_change_key, privacy_event_line, privacy_ok, privacy_time_label};
pub use crate::proposals::{ProposalCreateDraft, ProposalHandlers, ProposalReviewDraft, ReviewHandlers, can_review_proposal, can_submit_proposal, proposal_create_key, proposal_ok, proposal_review_key, proposal_status_label, review_action_label, review_ok, review_purchase_ok};
pub use crate::requisitions::{RequisitionChangeDraft, RequisitionChangeHandlers, RequisitionCreateDraft, RequisitionCreateHandlers, RequisitionList, RequisitionRecord, RequisitionRecordPane, RequisitionRecordPaneSection, RequisitionRecordSection, legal_requisition_actions, openings_of, requisition_action_label, requisition_change_key, requisition_create_key, requisition_detail_view, requisition_draft_ok, requisition_event_line, requisition_record_section_ok, requisition_row, requisition_rows, requisition_status_label, requisition_view};
pub use crate::shared::{Row, STAGES, View, action_label, amount_label, amount_minor_of, can_reject, candidate_current, conflict_blocked, currency_of, date_ok, document_held, entry_blocked, entry_error, error_line, flight_stamp, held_locked, held_uncertain, held_without_error, hide_pending, legal_actions, legal_actions_for, next_step, privacy_status_label, purchase_ok, read_error, recommendation_label, recommendation_of, retryable, schedule_of, scope_key, score_label, score_of, size_text, stage_label, stamp_guard, view};

#[cfg(test)]
mod tests {
    use super::{
        amount_label, amount_minor_of, application_change_key, application_event_line,
        application_handoff_id,
        can_draft_offer, can_reject, candidate_current,
        can_review_proposal, can_submit_proposal, change_ok, currency_of, date_ok, schedule_of,
        application_doc_context, application_doc_context_error,
        application_record_section_ok, application_view, candidate_privacy_record_section_ok,
        candidate_privacy_view,
        candidate_view,
        filter_applications, handoff_line,
        handoff_status_label, hire_handoff_consumed_label, hire_handoff_record_section_ok,
        hire_handoff_row, hire_handoff_rows, legal_actions,
        legal_actions_for, legal_offer_actions,
        legal_privacy_actions, legal_requisition_actions, next_step, offer_action_label,
        offer_change_ok, offer_draft_ok, privacy_action_label, privacy_action_note, purchase_ok,
        review_purchase_ok,
        privacy_change_key, privacy_event_line, privacy_ok, privacy_status_label,
        offer_status_label, openings_of, pipeline_jobs, proposal_ok, recommendation_label,
        recommendation_of, requisition_action_label, requisition_change_key, requisition_create_key,
        requisition_draft_ok, requisition_status_label, requisition_view, review_ok, score_label, score_of,
        stage_counts, stage_label, can_bind_document_set, can_manage_candidate_documents,
        can_manage_offer_documents, can_read_candidate_documents, can_read_offer_documents,
        can_consume_hire_handoff, can_create_hire_pay_group, candidate_document_description,
        candidate_document_label, candidate_document_visibility, candidate_row, document_active,
        document_add_key, document_bind_key, document_download_ok, document_lines,
        document_preview_ok, embedded_handoff_denied, hire_delivery_notice, hire_handoff_view,
        hire_workspace_view,
        plan_document_add,
        plan_document_bind, plan_hire_consume, plan_hire_pay_group_create, size_text,
        HireConsumeForm, HirePayGroupForm,
    };
    use crate::port::{
        Application, ApplicationAction, ApplicationDetail, ApplicationDocumentContext,
        ApplicationEvent, ApplicationPage, CandidatePrivacy, DocumentLink, DocumentPage,
        Candidate, DocumentSet, HireHandoff, HireHandoffDetail, HireHandoffQueueRow,
        HirePayGroupOption, HirePersonMatch, HirePurchase, HireReceipt, HireWorkspace,
        HireWorkspaceHandoff, Offer, OfferAction, Owner, PrivacyAction,
        PrivacyEvent, PrivacyPurchase, Proposal, ProposalAction, Recommendation, Requisition,
        RequisitionAction,
        UploadFile,
    };

    fn app(id: &str, title: &str, candidate: &str, state: &str) -> Application {
        Application {
            id: id.to_owned(),
            title: title.to_owned(),
            candidate: candidate.to_owned(),
            state: state.to_owned(),
        }
    }

    fn page() -> ApplicationPage {
        ApplicationPage {
            items: vec![
                app("a1", "Engineer", "Jane Doe", "applied"),
                app("a2", "Engineer", "John Smith", "interview"),
                app("a3", "Designer", "Ada Lovelace", "interview"),
                app("a4", "Designer", "Alan Turing", "rejected"),
            ],
        }
    }

    #[test]
    fn stage_counts_cover_pipeline_in_order() {
        let counts = stage_counts(&page());
        assert_eq!(counts[0], ("applied".to_owned(), 1));
        assert_eq!(counts[1], ("interview".to_owned(), 2));
        assert_eq!(counts[2], ("selected".to_owned(), 0));
        assert_eq!(counts[5], ("rejected".to_owned(), 1));
        assert_eq!(stage_label("offered"), "Offered");
        assert_eq!(stage_label("custom"), "custom");
    }

    #[test]
    fn filters_combine_stage_job_and_query() {
        let page = page();
        let by_stage = filter_applications(&page, Some("interview"), None, "");
        assert_eq!(by_stage.len(), 2);
        let by_job = filter_applications(&page, None, Some("Designer"), "");
        assert_eq!(by_job.len(), 2);
        let by_query = filter_applications(&page, None, None, "jane");
        assert_eq!(by_query.len(), 1);
        assert_eq!(by_query[0].id, "a1");
        let combined = filter_applications(&page, Some("interview"), Some("Designer"), "ada");
        assert_eq!(combined.len(), 1);
        assert_eq!(combined[0].id, "a3");
        assert!(filter_applications(&page, None, None, "nobody").is_empty());
        assert_eq!(filter_applications(&page, None, Some(""), "").len(), 4);
    }

    #[test]
    fn jobs_are_distinct_in_first_seen_order() {
        assert_eq!(
            pipeline_jobs(&page()),
            vec!["Engineer".to_owned(), "Designer".to_owned()]
        );
    }

    #[test]
    fn legal_actions_follow_owner_transitions() {
        use ApplicationAction::{Interview, Reassign, Reject, Reschedule, Select, Withdraw};
        assert_eq!(
            legal_actions("applied", Some(true), None),
            vec![Interview, Reject, Withdraw, Reassign]
        );
        assert_eq!(
            legal_actions("interview", Some(true), Some("accepted")),
            vec![Select, Reschedule, Withdraw, Reassign]
        );
        assert_eq!(
            legal_actions("interview", Some(true), Some("submitted")),
            vec![Reschedule, Withdraw, Reassign]
        );
        assert_eq!(
            legal_actions("selected", Some(true), None),
            vec![Withdraw, Reassign]
        );
        assert_eq!(legal_actions("offered", Some(true), None), vec![Reassign]);
        assert!(legal_actions("accepted", Some(true), None).is_empty());
        assert!(legal_actions("rejected", Some(true), None).is_empty());
        assert!(legal_actions("withdrawn", Some(true), None).is_empty());
        assert_eq!(
            legal_actions("applied", Some(false), None),
            vec![Interview, Reject, Withdraw, Reassign]
        );
        assert_eq!(legal_actions("offered", Some(false), None), vec![Reassign]);
    }

    #[test]
    fn change_validation_matches_owner_contract() {
        let owners = vec![Owner {
            id: "user-2".to_owned(),
            name: "Recruiter".to_owned(),
        }];
        assert!(change_ok(
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            &owners,
            "1800003600000",
            "1800007200000"
        ));
        assert!(!change_ok(
            ApplicationAction::Interview,
            "no",
            "",
            &owners,
            "1800003600000",
            "1800007200000"
        ));
        assert!(!change_ok(
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            &owners,
            "",
            ""
        ));
        assert!(!change_ok(
            ApplicationAction::Reschedule,
            "Ready to talk",
            "",
            &owners,
            "1800007200000",
            "1800003600000"
        ));
        assert!(change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            &owners,
            "",
            ""
        ));
        assert!(!change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            &owners,
            "",
            ""
        ));
        assert!(!change_ok(
            ApplicationAction::Reassign,
            "Owner left the company",
            "",
            &owners,
            "",
            ""
        ));
        assert_eq!(schedule_of("1800003600000", "1800007200000"), Some((1_800_003_600_000, 1_800_007_200_000)));
        assert_eq!(schedule_of(" 1800003600000 ", "1800007200000"), Some((1_800_003_600_000, 1_800_007_200_000)));
        assert_eq!(schedule_of("soon", "1800007200000"), None);
        assert_eq!(schedule_of("1800007200000", "1800003600000"), None);
        if let Some(key) = application_change_key() {
            assert!(erpx_client::wire::valid_command_key(&key));
            assert_ne!(key, application_change_key().unwrap_or_default());
        }
        let mut mine = detail("applied", None, Some(true), Some("user-1"), Some("user-1"));
        mine.created_by = Some("user-1".to_owned());
        assert!(!can_reject(&mine));
        assert!(!legal_actions_for(&mine).contains(&ApplicationAction::Reject));
        let mut theirs = detail("applied", None, Some(true), Some("user-2"), Some("user-1"));
        theirs.created_by = Some("user-1".to_owned());
        assert!(can_reject(&theirs));
        assert!(legal_actions_for(&theirs).contains(&ApplicationAction::Reject));
    }

    fn detail(
        state: &str,
        proposal: Option<Proposal>,
        can_review: Option<bool>,
        actor: Option<&str>,
        owner: Option<&str>,
    ) -> ApplicationDetail {
        ApplicationDetail {
            application: app("a1", "Engineer", "Jane Doe", state),
            requisition_id: None,
            candidate_email: None,
            retention_until: None,
            candidate_status: None,
            interview_starts_at: None,
            interview_ends_at: None,
            owner_eligible: Some(true),
            version: Some(4),
            can_write: Some(true),
            proposal_status: proposal.as_ref().map(|row| row.status.clone()),
            owners: Vec::new(),
            proposal,
            offer: None,
            can_review,
            actor_id: actor.map(str::to_owned),
            owner_id: owner.map(str::to_owned),
            created_by: None,
            history: Vec::new(),
            handoff: None,
            purchases: None,
        }
    }

    fn proposal(status: &str, submitted_by: &str) -> Proposal {
        Proposal {
            id: "talent-proposal-1".to_owned(),
            recommendation: "hire".to_owned(),
            score_bps: 8750,
            evidence: "Strong interview evidence".to_owned(),
            status: status.to_owned(),
            submitted_by: Some(submitted_by.to_owned()),
            application_id: Some("a1".to_owned()),
            version: 1,
        }
    }

    #[test]
    fn proposal_gates_fail_closed_without_proven_facts() {
        let open = detail(
            "interview",
            None,
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(can_submit_proposal(&open));
        assert!(!can_review_proposal(&open));
        let not_owner = detail(
            "interview",
            None,
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_submit_proposal(&not_owner));
        let unknown_actor = detail("interview", None, Some(true), None, Some("user-1"));
        assert!(!can_submit_proposal(&unknown_actor));
        let applied = detail("applied", None, Some(true), Some("user-1"), Some("user-1"));
        assert!(!can_submit_proposal(&applied));
        let submitted = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_submit_proposal(&submitted));
        assert!(can_review_proposal(&submitted));
        let own = detail(
            "interview",
            Some(proposal("submitted", "user-2")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_review_proposal(&own));
        let no_review_right = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(false),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_review_proposal(&no_review_right));
        let accepted = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        assert!(!can_review_proposal(&accepted));
    }

    #[test]
    fn stage_advancement_requires_current_candidate() {
        use ApplicationAction::{Interview, Select, Withdraw};
        let mut withdrawn_applied =
            detail("applied", None, Some(true), Some("user-1"), Some("user-1"));
        withdrawn_applied.candidate_status = Some("withdrawn".to_owned());
        assert!(!candidate_current(&withdrawn_applied));
        assert!(!legal_actions_for(&withdrawn_applied).contains(&Interview));
        assert!(legal_actions_for(&withdrawn_applied).contains(&Withdraw));
        let mut withdrawn_interview = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        withdrawn_interview.candidate_status = Some("withdrawn".to_owned());
        assert!(!legal_actions_for(&withdrawn_interview).contains(&Select));
        assert!(!legal_actions_for(&withdrawn_interview).contains(&ApplicationAction::Reschedule));
        assert!(legal_actions_for(&withdrawn_interview).contains(&Withdraw));
        let mut erased_interview = withdrawn_interview.clone();
        erased_interview.candidate_status = Some("erased".to_owned());
        assert!(!candidate_current(&erased_interview));
        assert!(!legal_actions_for(&erased_interview).contains(&Select));
        let mut expired = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        expired.candidate_status = Some("active".to_owned());
        expired.retention_until = Some("1970-01-01".to_owned());
        assert!(!candidate_current(&expired));
        assert!(!legal_actions_for(&expired).contains(&Select));
        let mut invalid_retention = expired.clone();
        invalid_retention.retention_until = Some("2027-13-01".to_owned());
        assert!(!candidate_current(&invalid_retention));
        let mut current = expired.clone();
        current.retention_until = Some("2999-01-01".to_owned());
        assert!(candidate_current(&current));
        assert!(legal_actions_for(&current).contains(&Select));
        assert!(legal_actions_for(&current).contains(&ApplicationAction::Reschedule));
        let absent = detail(
            "applied",
            None,
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(candidate_current(&absent));
        assert!(legal_actions_for(&absent).contains(&Interview));
        let mut blocked_submit =
            detail("interview", None, Some(true), Some("user-1"), Some("user-1"));
        blocked_submit.candidate_status = Some("withdrawn".to_owned());
        assert!(!can_submit_proposal(&blocked_submit));
        let mut open_submit = blocked_submit.clone();
        open_submit.candidate_status = Some("active".to_owned());
        open_submit.retention_until = Some("2999-01-01".to_owned());
        assert!(can_submit_proposal(&open_submit));
        let mut blocked_review = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        blocked_review.candidate_status = Some("withdrawn".to_owned());
        assert!(can_review_proposal(&blocked_review));
        assert!(!review_purchase_ok(&blocked_review, ProposalAction::Accept));
        assert!(review_purchase_ok(&blocked_review, ProposalAction::Reject));
        let mut open_review = blocked_review.clone();
        open_review.candidate_status = Some("active".to_owned());
        open_review.retention_until = Some("2999-01-01".to_owned());
        assert!(review_purchase_ok(&open_review, ProposalAction::Accept));
    }

    #[test]
    fn application_handoff_id_only_when_handoff_open() {
        let mut open = detail("accepted", None, Some(true), Some("user-1"), Some("user-1"));
        assert_eq!(application_handoff_id(&open), None);
        open.handoff = Some(HireHandoff {
            id: "hire1".to_owned(),
            offer_id: "offer1".to_owned(),
            candidate_id: "cand1".to_owned(),
            source_offer_version: 2,
            status: "open".to_owned(),
            created_at: 5,
        });
        assert_eq!(application_handoff_id(&open), Some("hire1"));
        open.handoff.as_mut().expect("handoff").id = "  ".to_owned();
        assert_eq!(application_handoff_id(&open), None);
    }

    fn buy(
        capability: &str,
        new_work: bool,
        settle_existing: bool,
    ) -> std::collections::BTreeMap<String, PrivacyPurchase> {
        std::collections::BTreeMap::from([(
            capability.to_owned(),
            PrivacyPurchase {
                new_work,
                settle_existing,
                history: true,
                revision: "rev-1".to_owned(),
            },
        )])
    }

    #[test]
    fn detail_purchase_gates_follow_capability_and_purpose() {
        let mut open = detail(
            "interview",
            None,
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(purchase_ok(&open, "recruit.applications", false));
        assert!(can_submit_proposal(&open));
        open.purchases = Some(buy("recruit.applications", false, true));
        assert!(!purchase_ok(&open, "recruit.applications", false));
        assert!(purchase_ok(&open, "recruit.applications", true));
        assert!(!can_submit_proposal(&open));
        assert!(!legal_actions_for(&open).contains(&ApplicationAction::Select));
        assert!(legal_actions_for(&open).contains(&ApplicationAction::Withdraw));
        open.purchases = Some(buy("recruit.offers", true, true));
        assert!(!can_submit_proposal(&open));
        assert!(legal_actions_for(&open).is_empty());
        let mut submitted = detail(
            "interview",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        submitted.purchases = Some(buy("recruit.applications", false, true));
        assert!(can_review_proposal(&submitted));
        assert!(!review_purchase_ok(&submitted, ProposalAction::Accept));
        assert!(review_purchase_ok(&submitted, ProposalAction::Reject));
        submitted.purchases = Some(buy("recruit.applications", false, false));
        assert!(!can_review_proposal(&submitted));
        let mut chosen = selected_detail(None);
        chosen.purchases = Some(buy("recruit.offers", false, true));
        assert!(!can_draft_offer(&chosen));
        let mut sent = selected_detail(Some(offer_row("sent", "user-1")));
        sent.purchases = Some(buy("recruit.offers", true, false));
        assert!(legal_offer_actions(&sent).is_empty());
        sent.purchases = Some(buy("recruit.offers", false, true));
        assert_eq!(
            legal_offer_actions(&sent),
            vec![
                OfferAction::Accept,
                OfferAction::Decline,
                OfferAction::Withdraw
            ]
        );
    }

    #[test]
    fn proposal_inputs_follow_owner_bounds() {
        assert_eq!(score_of("8750"), Some(8750));
        assert_eq!(score_of(" 0 "), Some(0));
        assert_eq!(score_of("10001"), None);
        assert_eq!(score_of("-1"), None);
        assert_eq!(score_of("87.5"), None);
        assert_eq!(score_label(8750), "87.50%");
        assert_eq!(score_label(5), "0.05%");
        assert!(proposal_ok("8750", "Strong interview evidence"));
        assert!(!proposal_ok("8750", "no"));
        assert!(!proposal_ok("10001", "Strong interview evidence"));
        assert!(review_ok("Panel agrees"));
        assert!(!review_ok("no"));
        assert_eq!(recommendation_of("hold"), Some(Recommendation::Hold));
        assert_eq!(recommendation_of("maybe"), None);
        assert_eq!(recommendation_label("reject"), "Reject");
    }

    #[test]
    fn history_and_handoff_lines_follow_owner_facts() {
        let event = ApplicationEvent {
            id: "talent-app-event-k2".to_owned(),
            application_id: Some("a1".to_owned()),
            version: 2,
            action: "interview".to_owned(),
            actor_id: "user-2".to_owned(),
            reason: "Panel scheduled for Tuesday".to_owned(),
            status: "interview".to_owned(),
            created_at: 1764100000000,
        };
        assert_eq!(
            application_event_line(&event),
            "Version 2 · interview · Panel scheduled for Tuesday"
        );
        let handoff = HireHandoff {
            id: "talent-hire-k3".to_owned(),
            offer_id: "talent-offer-1".to_owned(),
            candidate_id: "cand1".to_owned(),
            source_offer_version: 5,
            status: "open".to_owned(),
            created_at: 1764200000000,
        };
        assert_eq!(handoff_status_label("open"), "Open");
        assert_eq!(handoff_status_label("other"), "other");
        assert_eq!(handoff_line(&handoff), "Accepted offer version 5 · Open");
    }

    #[test]
    fn hire_handoff_queue_rows_follow_owner_facts() {
        let row = HireHandoffQueueRow {
            id: "hire1".to_owned(),
            offer_id: "offer1".to_owned(),
            application_id: "app1".to_owned(),
            candidate_id: "cand1".to_owned(),
            candidate_version: 3,
            offer_version: 4,
            currency: "THB".to_owned(),
            base_amount_minor: 6500000,
            start_date: "2027-03-01".to_owned(),
            job_title: "Engineer".to_owned(),
            legal_name: "Jane Doe".to_owned(),
            candidate_status: "accepted".to_owned(),
            consumed: false,
            created_at: 42,
        };
        let rendered = hire_handoff_row(&row);
        assert_eq!(rendered.id, "hire1");
        assert_eq!(rendered.title, "Jane Doe");
        assert_eq!(rendered.sub, "Engineer · Waiting for People");
        assert_eq!(rendered.amount, "THB 65000.00");
        let erased = HireHandoffQueueRow {
            candidate_status: "erased".to_owned(),
            ..row.clone()
        };
        let rendered = hire_handoff_row(&erased);
        assert_eq!(rendered.title, "Erased candidate");
        assert_eq!(rendered.sub, "Engineer · Waiting for People");
        assert_eq!(hire_handoff_rows(&[row]).len(), 1);
        assert_eq!(hire_handoff_consumed_label(true), "Consumed by People");
        assert_eq!(hire_handoff_consumed_label(false), "Waiting for People");
    }

    #[test]
    fn hire_handoff_and_privacy_section_gates_allow_overview_only() {
        for gate in [
            hire_handoff_record_section_ok as fn(&str) -> bool,
            candidate_privacy_record_section_ok,
        ] {
            assert!(gate(""));
            assert!(gate("overview"));
            assert!(!gate("history"));
            assert!(!gate("Overview"));
            assert!(!gate(" overview"));
        }
    }

    #[test]
    fn application_record_section_allows_overview_only() {
        assert!(application_record_section_ok(""));
        assert!(application_record_section_ok("overview"));
        assert!(!application_record_section_ok("history"));
        assert!(!application_record_section_ok("documents"));
        assert!(!application_record_section_ok("profile"));
        assert!(!application_record_section_ok("Overview"));
        assert!(!application_record_section_ok(" overview"));
    }

    #[test]
    fn application_record_forbidden_fails_closed_without_retry() {
        use super::View;
        use crate::port::RecruitError;
        assert!(application_record_section_ok("overview"));
        assert!(application_record_section_ok(""));
        assert!(!application_record_section_ok("history"));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            application_view(true, Some(&failed), Some("a1")),
            View::Wait
        ));
        match application_view(false, Some(&failed), Some("a1")) {
            View::Fail(error) => {
                assert_eq!(*error, RecruitError::Forbidden);
                let line = super::error_line(error);
                assert!(line.contains("Access denied"), "{line}");
                assert!(!line.contains("Sign-in required"), "{line}");
                assert!(!super::retryable(error));
            }
            View::Ready(_) => panic!("forbidden application must not render record"),
            View::Wait => panic!("settled forbidden application must not wait"),
        }
    }

    #[test]
    fn application_doc_context_denied_hides_panels_without_retry() {
        use crate::port::RecruitError;
        let ctx = doc_context();
        let ready = Ok(Some(ctx.clone()));
        assert_eq!(
            application_doc_context(false, false, Some(&ready)),
            Some(ctx.clone())
        );
        assert_eq!(
            application_doc_context_error(false, false, Some(&ready)),
            None
        );
        let denied = Err(RecruitError::Forbidden);
        assert_eq!(application_doc_context(false, false, Some(&denied)), None);
        assert_eq!(
            application_doc_context_error(false, false, Some(&denied)),
            None
        );
        let unavailable = Err(RecruitError::Unavailable("down".to_owned()));
        assert_eq!(
            application_doc_context(false, false, Some(&unavailable)),
            None
        );
        let error = application_doc_context_error(false, false, Some(&unavailable))
            .expect("unavailable document context must surface for retry");
        assert!(super::retryable(&error));
        let expired = Err(RecruitError::Unauthorized);
        assert!(application_doc_context_error(false, false, Some(&expired)).is_some());
        for error in [
            RecruitError::NotFound,
            RecruitError::Conflict("stale".to_owned()),
            RecruitError::Invalid("bad".to_owned()),
        ] {
            let failed = Err(error.clone());
            assert_eq!(application_doc_context(false, false, Some(&failed)), None);
            assert_eq!(
                application_doc_context_error(false, false, Some(&failed)),
                Some(error.clone())
            );
            assert!(!super::retryable(&error));
        }
        assert_eq!(
            application_doc_context_error(true, false, Some(&unavailable)),
            None
        );
        assert_eq!(
            application_doc_context_error(false, true, Some(&unavailable)),
            None
        );
        assert_eq!(application_doc_context(true, false, Some(&ready)), None);
        assert_eq!(application_doc_context(false, true, Some(&ready)), None);
    }

    fn next_steps_follow_pipeline() {
        assert_eq!(next_step("applied"), Some("Schedule interview"));
        assert_eq!(next_step("interview"), Some("Record proposal"));
        assert_eq!(next_step("selected"), Some("Complete offer"));
        assert_eq!(next_step("offered"), Some("Complete offer"));
        assert_eq!(next_step("accepted"), Some("Hired"));
        assert_eq!(next_step("rejected"), None);
        assert_eq!(next_step("withdrawn"), None);
    }

    fn offer_row(status: &str, created_by: &str) -> Offer {
        Offer {
            id: "talent-offer-1".to_owned(),
            application_id: Some("a1".to_owned()),
            application_version: 4,
            currency: "THB".to_owned(),
            base_amount_minor: 4500050,
            start_date: "2026-11-25".to_owned(),
            expires_on: "2026-12-01".to_owned(),
            terms: "Twelve-month contract".to_owned(),
            status: status.to_owned(),
            created_by: Some(created_by.to_owned()),
            approved_by: None,
            accepted_evidence: None,
            version: 2,
        }
    }

    fn selected_detail(offer: Option<Offer>) -> ApplicationDetail {
        let mut detail = detail(
            "selected",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-2"),
            Some("user-1"),
        );
        detail.offer = offer;
        detail
    }

    #[test]
    fn offer_gates_fail_closed_without_proven_facts() {
        assert!(can_draft_offer(&selected_detail(None)));
        assert!(!can_draft_offer(&selected_detail(Some(offer_row(
            "draft", "user-1"
        )))));
        let interview = detail(
            "interview",
            Some(proposal("accepted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(!can_draft_offer(&interview));
        let submitted = detail(
            "selected",
            Some(proposal("submitted", "user-1")),
            Some(true),
            Some("user-1"),
            Some("user-1"),
        );
        assert!(!can_draft_offer(&submitted));
        let mut read_only = selected_detail(None);
        read_only.can_write = Some(false);
        assert!(!can_draft_offer(&read_only));
        assert!(legal_offer_actions(&selected_detail(None)).is_empty());
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("draft", "user-1")))),
            vec![OfferAction::Approve, OfferAction::Withdraw]
        );
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("draft", "user-2")))),
            vec![OfferAction::Withdraw]
        );
        let mut no_review = selected_detail(Some(offer_row("draft", "user-1")));
        no_review.can_review = Some(false);
        assert_eq!(legal_offer_actions(&no_review), vec![OfferAction::Withdraw]);
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("approved", "user-1")))),
            vec![OfferAction::Send, OfferAction::Withdraw]
        );
        assert_eq!(
            legal_offer_actions(&selected_detail(Some(offer_row("sent", "user-1")))),
            vec![
                OfferAction::Accept,
                OfferAction::Decline,
                OfferAction::Withdraw
            ]
        );
        assert!(
            legal_offer_actions(&selected_detail(Some(offer_row("accepted", "user-1")))).is_empty()
        );
        assert!(
            legal_offer_actions(&selected_detail(Some(offer_row("withdrawn", "user-1"))))
                .is_empty()
        );
        let mut read_only_offer = selected_detail(Some(offer_row("sent", "user-1")));
        read_only_offer.can_write = Some(false);
        assert!(legal_offer_actions(&read_only_offer).is_empty());
    }

    #[test]
    fn offer_inputs_follow_owner_bounds() {
        assert_eq!(amount_minor_of("45000.50"), Some(4500050));
        assert_eq!(amount_minor_of("45000"), Some(4500000));
        assert_eq!(amount_minor_of("45000.5"), Some(4500050));
        assert_eq!(amount_minor_of("0.05"), Some(5));
        assert_eq!(amount_minor_of("45.005"), None);
        assert_eq!(amount_minor_of("-1"), None);
        assert_eq!(amount_minor_of(""), None);
        assert_eq!(amount_minor_of("90000000000000.01"), None);
        assert_eq!(currency_of(" thb "), Some("THB".to_owned()));
        assert_eq!(currency_of("TH"), None);
        assert_eq!(currency_of("T1B"), None);
        assert!(date_ok("2028-02-29"));
        assert!(!date_ok("2026-02-29"));
        assert!(!date_ok("2026-13-01"));
        assert!(!date_ok("2026-1-01"));
        assert!(offer_draft_ok(
            "THB",
            "45000.50",
            "2026-11-25",
            "2026-12-01",
            "Twelve-month contract"
        ));
        assert!(!offer_draft_ok(
            "THB",
            "45000.50",
            "2026-12-01",
            "2026-11-25",
            "Twelve-month contract"
        ));
        assert!(!offer_draft_ok(
            "THB",
            "bad",
            "2026-11-25",
            "2026-12-01",
            "Twelve-month contract"
        ));
        assert!(!offer_draft_ok(
            "THB",
            "45000.50",
            "2026-11-25",
            "2026-12-01",
            "no"
        ));
        assert!(offer_change_ok(
            OfferAction::Accept,
            "Candidate accepted it",
            "Signed letter received"
        ));
        assert!(!offer_change_ok(
            OfferAction::Accept,
            "Candidate accepted it",
            ""
        ));
        assert!(!offer_change_ok(
            OfferAction::Accept,
            "no",
            "Signed letter received"
        ));
        assert!(offer_change_ok(
            OfferAction::Send,
            "Send the approved offer",
            ""
        ));
        assert_eq!(amount_label(4500050, "THB"), "THB 45000.50");
        assert_eq!(amount_label(5, "THB"), "THB 0.05");
        assert_eq!(offer_status_label("sent"), "Sent");
        assert_eq!(offer_action_label(OfferAction::Accept), "Accept offer");
        assert_eq!(offer_action_label(OfferAction::Approve), "Approve offer");
    }

    #[test]
    fn requisition_inputs_follow_owner_bounds() {
        assert_eq!(openings_of("1"), Some(1));
        assert_eq!(openings_of(" 1000 "), Some(1000));
        assert_eq!(openings_of("0"), None);
        assert_eq!(openings_of("1001"), None);
        assert_eq!(openings_of("two"), None);
        assert_eq!(openings_of("1.5"), None);
        assert!(requisition_draft_ok(
            "Service specialist",
            "2",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "A",
            "2",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "Service specialist",
            "0",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "Service specialist",
            "2",
            "2026-02-29",
            "Serve customer cases."
        ));
        assert!(!requisition_draft_ok(
            "Service specialist",
            "2",
            "2026-11-01",
            "No"
        ));
        assert!(!requisition_draft_ok(
            "Bad\ttitle",
            "2",
            "2026-11-01",
            "Serve customer cases."
        ));
        assert_eq!(requisition_status_label("draft"), "Draft");
        assert_eq!(requisition_status_label("open"), "Open");
        assert_eq!(requisition_status_label("cancelled"), "Cancelled");
        let key = requisition_create_key().expect("requisition create key");
        assert!(key.starts_with("rec-requisition-"));
        assert!((8..=180).contains(&key.len()));
    }

    fn req(
        state: &str,
        approve: Option<bool>,
        open: Option<bool>,
        close: Option<bool>,
        cancel: Option<bool>,
    ) -> Requisition {
        Requisition {
            id: "req1".to_owned(),
            title: "Engineer".to_owned(),
            openings: 2,
            starts: "2027-01-15".to_owned(),
            state: state.to_owned(),
            version: 2,
            created_by: Some("user-1".to_owned()),
            can_approve: approve,
            can_reject: approve,
            can_open: open,
            can_close: close,
            can_cancel: cancel,
        }
    }

    #[test]
    fn requisition_actions_follow_status_and_server_flags() {
        assert_eq!(
            legal_requisition_actions(&req(
                "draft",
                Some(true),
                Some(false),
                Some(false),
                Some(true)
            )),
            vec![
                RequisitionAction::Approve,
                RequisitionAction::Reject,
                RequisitionAction::Cancel
            ]
        );
        assert_eq!(
            legal_requisition_actions(&req(
                "draft",
                Some(false),
                Some(false),
                Some(false),
                Some(true)
            )),
            vec![RequisitionAction::Cancel]
        );
        assert_eq!(
            legal_requisition_actions(&req(
                "approved",
                Some(false),
                Some(true),
                Some(false),
                Some(false)
            )),
            vec![RequisitionAction::Open]
        );
        assert_eq!(
            legal_requisition_actions(&req(
                "open",
                Some(false),
                Some(false),
                Some(true),
                Some(false)
            )),
            vec![RequisitionAction::Close]
        );
        for state in ["rejected", "closed", "cancelled"] {
            assert!(
                legal_requisition_actions(&req(
                    state,
                    Some(true),
                    Some(true),
                    Some(true),
                    Some(true)
                ))
                .is_empty(),
                "{state}"
            );
        }
        assert!(legal_requisition_actions(&req("draft", None, None, None, None)).is_empty());
        assert!(legal_requisition_actions(&req("approved", None, None, None, None)).is_empty());
        assert!(legal_requisition_actions(&req("open", None, None, None, None)).is_empty());
        assert_eq!(
            requisition_action_label(RequisitionAction::Approve),
            "Approve requisition"
        );
        assert_eq!(
            requisition_action_label(RequisitionAction::Cancel),
            "Cancel requisition"
        );
        let key = requisition_change_key().expect("requisition change key");
        assert!(key.starts_with("rec-requisition-change-"));
        assert!((8..=180).contains(&key.len()));
    }

    #[test]
    fn held_intents_lock_only_while_pending_or_uncertain() {
        use crate::port::RecruitError;
        let lost = RecruitError::Unavailable("lost".into());
        let denied = RecruitError::Unauthorized;
        let forbidden = RecruitError::Forbidden;
        let conflict = RecruitError::Conflict("moved".into());
        let invalid = RecruitError::Invalid("bad".into());
        assert!(super::held_locked(true, true, None));
        assert!(super::held_locked(true, false, Some(&lost)));
        assert!(super::held_locked(true, false, Some(&denied)));
        assert!(!super::held_locked(true, false, Some(&forbidden)));
        assert!(!super::held_locked(true, false, Some(&conflict)));
        assert!(!super::held_locked(true, false, Some(&invalid)));
        assert!(!super::held_locked(true, false, None));
        assert!(!super::held_locked(false, true, Some(&lost)));
        assert!(super::held_uncertain(true, Some(&lost)));
        assert!(!super::held_uncertain(true, Some(&forbidden)));
        assert!(!super::held_uncertain(true, Some(&conflict)));
        assert!(!super::held_uncertain(false, Some(&lost)));
    }

    #[test]
    fn document_held_pairs_each_draft_with_its_own_error() {
        use crate::port::RecruitError;
        let lost = RecruitError::Unavailable("confirmation could not be read".into());
        let expired = RecruitError::Unauthorized;
        let forbidden = RecruitError::Forbidden;
        let conflict = RecruitError::Conflict("moved".into());
        assert!(super::document_held(true, Some(&lost), false, None));
        assert!(super::document_held(false, None, true, Some(&lost)));
        assert!(super::document_held(true, None, true, Some(&lost)));
        assert!(super::document_held(true, Some(&lost), true, None));
        assert!(super::document_held(true, Some(&expired), false, None));
        assert!(super::document_held(false, None, true, Some(&expired)));
        assert!(!super::document_held(true, None, true, None));
        assert!(!super::document_held(true, Some(&forbidden), false, None));
        assert!(!super::document_held(false, None, true, Some(&forbidden)));
        assert!(!super::document_held(true, Some(&conflict), true, None));
        assert!(!super::document_held(false, Some(&lost), false, None));
        assert!(!super::document_held(false, None, false, Some(&lost)));
    }

    #[test]
    fn forbidden_error_reads_as_denied_but_is_not_retryable_or_held() {
        use crate::port::RecruitError;
        let forbidden = RecruitError::Forbidden;
        assert!(!super::retryable(&forbidden));
        assert!(!super::held_uncertain(true, Some(&forbidden)));
        assert!(!super::held_locked(true, false, Some(&forbidden)));
        let line = super::error_line(&forbidden);
        assert!(line.contains("Access denied"), "{line}");
        assert!(!line.contains("Sign-in required"), "{line}");
        assert_ne!(line, super::error_line(&RecruitError::Unauthorized));
        assert_eq!(forbidden.to_string(), "forbidden");
        assert!(super::retryable(&RecruitError::Unauthorized));
    }

    #[test]
    fn embedded_home_handoff_denial_hides_failure_but_dedicated_view_stays_denied() {
        use super::View;
        use crate::port::RecruitError;
        assert!(embedded_handoff_denied(Some(&RecruitError::Forbidden)));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Unauthorized)));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Unavailable(
            "lost".into()
        ))));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Conflict(
            "moved".into()
        ))));
        assert!(!embedded_handoff_denied(Some(&RecruitError::Invalid(
            "bad".into()
        ))));
        assert!(!embedded_handoff_denied(None));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            hire_handoff_view(false, Some(&failed), Some("hand-1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
    }

    #[test]
    fn read_error_surfaces_home_failures_for_recovery_or_denial() {
        use crate::port::{RecruitError, RequisitionPage};
        let waiting: Option<Result<RequisitionPage, RecruitError>> = None;
        assert!(super::read_error(waiting.as_ref()).is_none());
        let ready: Option<Result<RequisitionPage, RecruitError>> =
            Some(Ok(RequisitionPage { items: Vec::new() }));
        assert!(super::read_error(ready.as_ref()).is_none());
        let expired: Option<Result<RequisitionPage, RecruitError>> =
            Some(Err(RecruitError::Unauthorized));
        let expired_error = super::read_error(expired.as_ref()).expect("failed read");
        assert!(super::retryable(&expired_error));
        let lost: Option<Result<RequisitionPage, RecruitError>> =
            Some(Err(RecruitError::Unavailable("lost".into())));
        let lost_error = super::read_error(lost.as_ref()).expect("failed read");
        assert!(super::retryable(&lost_error));
        let denied: Option<Result<RequisitionPage, RecruitError>> =
            Some(Err(RecruitError::Forbidden));
        let denied_error = super::read_error(denied.as_ref()).expect("failed read");
        assert!(!super::retryable(&denied_error));
        let line = super::error_line(&denied_error);
        assert!(line.contains("Access denied"), "{line}");
        assert!(!line.contains("Sign-in required"), "{line}");
    }

    #[test]
    fn home_entry_denial_blocks_workspace_and_unavailable_is_retryable() {
        use crate::port::{RecruitError, Workspace};
        let waiting: Option<Result<Workspace, RecruitError>> = None;
        assert!(super::entry_error(waiting.as_ref()).is_none());
        let opened: Option<Result<Workspace, RecruitError>> = Some(Ok(Workspace {
            requisitions: Vec::new(),
            candidates: Vec::new(),
            people: Vec::new(),
            can_write: None,
            purchases_present: false,
            candidate_new_work: false,
            application_new_work: false,
        }));
        assert!(super::entry_error(opened.as_ref()).is_none());
        let expired: Option<Result<Workspace, RecruitError>> =
            Some(Err(RecruitError::Unauthorized));
        let expired_error = super::entry_error(expired.as_ref()).expect("entry denied");
        assert!(super::retryable(&expired_error));
        let expired_line = super::error_line(&expired_error);
        assert!(expired_line.contains("Sign-in required"), "{expired_line}");
        assert!(!expired_line.contains("Access denied"), "{expired_line}");
        let denied: Option<Result<Workspace, RecruitError>> =
            Some(Err(RecruitError::Forbidden));
        let denied_error = super::entry_error(denied.as_ref()).expect("entry denied");
        assert!(!super::retryable(&denied_error));
        let denied_line = super::error_line(&denied_error);
        assert!(denied_line.contains("Access denied"), "{denied_line}");
        assert!(!denied_line.contains("Sign-in required"), "{denied_line}");
        let lost: Option<Result<Workspace, RecruitError>> =
            Some(Err(RecruitError::Unavailable("down".into())));
        let lost_error = super::entry_error(lost.as_ref()).expect("entry failed");
        assert!(super::retryable(&lost_error));
        assert_eq!(super::error_line(&lost_error), "down");
    }

    #[test]
    fn home_workspace_failure_blocks_home_on_any_entry_error() {
        use crate::port::{RecruitError, Workspace};
        assert!(!super::entry_blocked(None));
        let opened: Option<Result<Workspace, RecruitError>> = Some(Ok(Workspace {
            requisitions: Vec::new(),
            candidates: Vec::new(),
            people: Vec::new(),
            can_write: None,
            purchases_present: false,
            candidate_new_work: false,
            application_new_work: false,
        }));
        assert!(!super::entry_blocked(super::entry_error(opened.as_ref()).as_ref()));
        let expired = RecruitError::Unauthorized;
        assert!(super::entry_blocked(Some(&expired)));
        assert!(super::retryable(&expired));
        assert!(super::error_line(&expired).contains("Sign-in required"));
        let denied = RecruitError::Forbidden;
        assert!(super::entry_blocked(Some(&denied)));
        assert!(!super::retryable(&denied));
        assert!(super::error_line(&denied).contains("Access denied"));
        let lost = RecruitError::Unavailable("down".into());
        assert!(super::entry_blocked(Some(&lost)));
        assert!(super::retryable(&lost));
        let invalid = RecruitError::Invalid("bad".into());
        assert!(super::entry_blocked(Some(&invalid)));
        assert_eq!(super::error_line(&invalid), "bad");
        let missing = RecruitError::NotFound;
        assert!(super::entry_blocked(Some(&missing)));
        assert_eq!(super::error_line(&missing), "That record was not found.");
    }

    #[test]
    fn home_application_rows_mask_erased_candidates_and_label_stages() {
        use crate::port::{
            Application, ApplicationPage, Candidate, ERASED_CANDIDATE_LABEL as LABEL,
        };
        let page = ApplicationPage {
            items: vec![
                Application {
                    id: "app1".to_owned(),
                    title: "Engineer".to_owned(),
                    candidate: LABEL.to_owned(),
                    state: "interview".to_owned(),
                },
                Application {
                    id: "app2".to_owned(),
                    title: "Designer".to_owned(),
                    candidate: "Jane Doe".to_owned(),
                    state: "applied".to_owned(),
                },
                Application {
                    id: "app3".to_owned(),
                    title: "Engineer".to_owned(),
                    candidate: LABEL.to_owned(),
                    state: "rejected".to_owned(),
                },
            ],
        };
        let candidates = vec![
            Candidate {
                id: "cand1".to_owned(),
                name: "Jane Doe".to_owned(),
                email: "jane.doe@example.com".to_owned(),
                phone: None,
                retention_until: "2028-01-01".to_owned(),
                status: "erased".to_owned(),
                version: 3,
                updated_at: 5,
            },
            Candidate {
                id: "cand2".to_owned(),
                name: "John Smith".to_owned(),
                email: "john@example.test".to_owned(),
                phone: None,
                retention_until: "2028-01-01".to_owned(),
                status: "active".to_owned(),
                version: 1,
                updated_at: 5,
            },
        ];
        assert_eq!(super::candidate_rows(&candidates)[0].title, LABEL);
        let rows = super::home_application_rows(&page);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "app1");
        assert_eq!(rows[0].title, "Engineer");
        assert_eq!(rows[0].sub, LABEL);
        assert_eq!(rows[0].amount, "Interview");
        assert_eq!(rows[1].sub, "Jane Doe");
        assert_eq!(rows[1].amount, "Applied");
        assert_eq!(rows[2].sub, LABEL);
        assert_eq!(rows[2].amount, "Rejected");
        assert_eq!(super::home_application_candidate(&page.items[1]), "Jane Doe");
        assert_eq!(super::home_application_candidate(&page.items[2]), LABEL);
    }

    #[test]
    fn conflict_blocks_submit_until_refresh() {
        use crate::port::RecruitError;
        assert!(super::conflict_blocked(Some(&RecruitError::Conflict(
            "moved".into()
        ))));
        assert!(!super::conflict_blocked(Some(&RecruitError::Invalid(
            "bad".into()
        ))));
        assert!(!super::conflict_blocked(Some(&RecruitError::Forbidden)));
        assert!(!super::conflict_blocked(Some(&RecruitError::Unavailable(
            "lost".into()
        ))));
        assert!(!super::conflict_blocked(None));
    }

    #[test]
    fn held_without_error_blocks_a_second_submit() {
        use crate::port::RecruitError;
        assert!(super::held_without_error(true, None));
        assert!(!super::held_without_error(
            true,
            Some(&RecruitError::Conflict("moved".into()))
        ));
        assert!(!super::held_without_error(
            true,
            Some(&RecruitError::Invalid("bad".into()))
        ));
        assert!(!super::held_without_error(
            true,
            Some(&RecruitError::Unavailable("lost".into()))
        ));
        assert!(!super::held_without_error(false, None));
    }

    #[test]
    fn pending_hides_stale_result_until_settled() {
        use crate::port::RecruitError;
        let stale = Some(RecruitError::Forbidden);
        assert_eq!(super::hide_pending(true, stale.clone()), None);
        assert_eq!(super::hide_pending(false, stale.clone()), stale);
        let flight = super::hide_pending(true, Some(RecruitError::Forbidden));
        assert!(super::held_locked(true, true, flight.as_ref()));
        assert!(super::held_without_error(true, flight.as_ref()));
        let settled = super::hide_pending(false, Some(RecruitError::Forbidden));
        assert!(!super::held_locked(true, false, settled.as_ref()));
        let lost = super::hide_pending(false, Some(RecruitError::Unavailable("lost".into())));
        assert!(super::held_locked(true, false, lost.as_ref()));
        assert!(super::held_uncertain(true, lost.as_ref()));
    }

    #[test]
    fn reject_hidden_without_both_parties_present_and_unequal() {
        for (actor, created) in [
            (None, Some("user-1")),
            (Some("user-1"), None),
            (None, None),
            (Some(""), Some("user-1")),
            (Some("user-1"), Some("")),
            (Some("user-1"), Some("user-1")),
        ] {
            let mut seen = detail("applied", None, Some(true), actor, Some("user-1"));
            seen.created_by = created.map(str::to_owned);
            assert!(!can_reject(&seen), "actor: {actor:?} created: {created:?}");
            assert!(
                !legal_actions_for(&seen).contains(&ApplicationAction::Reject),
                "actor: {actor:?} created: {created:?}"
            );
        }
        let mut theirs = detail("applied", None, Some(true), Some("user-2"), Some("user-1"));
        theirs.created_by = Some("user-1".to_owned());
        assert!(can_reject(&theirs));
        assert!(legal_actions_for(&theirs).contains(&ApplicationAction::Reject));
    }

    #[test]
    fn change_submit_rechecks_write_legal_action_and_input() {
        let mut seen = detail("applied", None, Some(true), Some("user-2"), Some("user-1"));
        seen.created_by = Some("user-1".to_owned());
        seen.owners = vec![Owner {
            id: "user-2".to_owned(),
            name: "Recruiter".to_owned(),
        }];
        assert!(super::change_submit_ok(
            &seen,
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            "1800003600000",
            "1800007200000"
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Interview,
            "no",
            "",
            "1800003600000",
            "1800007200000"
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Select,
            "Ready to talk",
            "",
            "",
            ""
        ));
        let mut read_only = seen.clone();
        read_only.can_write = Some(false);
        assert!(!super::change_submit_ok(
            &read_only,
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            "1800003600000",
            "1800007200000"
        ));
        let mut unknown_write = seen.clone();
        unknown_write.can_write = None;
        assert!(!super::change_submit_ok(
            &unknown_write,
            ApplicationAction::Interview,
            "Ready to talk",
            "",
            "1800003600000",
            "1800007200000"
        ));
        let mut ineligible = seen.clone();
        ineligible.owner_eligible = Some(false);
        assert!(super::change_submit_ok(
            &ineligible,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            "",
            ""
        ));
        assert!(!super::change_submit_ok(
            &ineligible,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            "",
            ""
        ));
        assert!(super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            "",
            ""
        ));
    }

    fn handoff_detail(id: &str) -> HireHandoffDetail {
        HireHandoffDetail {
            id: id.to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "br1".to_owned(),
            department_id: None,
            offer_id: "off1".to_owned(),
            offer_version: 2,
            offer_status: "accepted".to_owned(),
            source_offer_version: 2,
            application_id: "app1".to_owned(),
            candidate_id: "cand1".to_owned(),
            candidate_version: 3,
            candidate_status: "selected".to_owned(),
            retention_until: "2028-01-01".to_owned(),
            legal_name: "Jane Doe".to_owned(),
            email: "jane@example.com".to_owned(),
            phone: Some("0812345678".to_owned()),
            consent_evidence: "consent-1".to_owned(),
            accepted_evidence: None,
            currency: "THB".to_owned(),
            base_amount_minor: 100,
            start_date: "2027-01-04".to_owned(),
            job_title: "Engineer".to_owned(),
            status: "open".to_owned(),
            created_at: 1,
        }
    }

    #[test]
    fn hire_handoff_view_hides_pending_and_stale_detail() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(handoff_detail("hand-1")));
        let stale = Ok(Some(handoff_detail("hand-2")));
        assert!(matches!(
            hire_handoff_view(true, Some(&matching), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_handoff_view(true, Some(&Ok(None)), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_handoff_view(false, Some(&stale), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_handoff_view(false, Some(&matching), None),
            View::Wait
        ));
        match hire_handoff_view(false, Some(&matching), Some("hand-1")) {
            View::Ready(Some(detail)) => assert_eq!(detail.id, "hand-1"),
            View::Ready(None) => panic!("matching detail must be ready"),
            View::Wait => panic!("matching detail must not wait"),
            View::Fail(_) => panic!("matching detail must not fail"),
        }
        assert!(matches!(
            hire_handoff_view(false, Some(&Ok(None)), Some("hand-9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            hire_handoff_view(false, Some(&failed), Some("hand-1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            hire_handoff_view(false, None, Some("hand-1")),
            View::Wait
        ));
    }

    fn candidate_row_for(id: &str) -> Candidate {
        Candidate {
            id: id.to_owned(),
            name: "Jane Doe".to_owned(),
            email: "jane@example.com".to_owned(),
            phone: Some("0812345678".to_owned()),
            retention_until: "2028-01-01".to_owned(),
            status: "active".to_owned(),
            version: 3,
            updated_at: 5,
        }
    }

    #[test]
    fn candidate_record_section_ok_accepts_empty_and_overview_only() {
        assert!(super::candidate_record_section_ok(""));
        assert!(super::candidate_record_section_ok("overview"));
        assert!(!super::candidate_record_section_ok("history"));
        assert!(!super::candidate_record_section_ok("Overview"));
    }

    #[test]
    fn candidate_record_section_default_slot_is_index_overview_only() {
        assert!(super::candidate_record_section_is_index("overview"));
        assert!(super::candidate_record_section_is_index(""));
        assert!(!super::candidate_record_section_is_index("history"));
        assert!(!super::candidate_record_section_is_index("documents"));
        assert!(!super::candidate_record_section_is_index("Overview"));
    }

    #[test]
    fn candidate_view_hides_pending_and_stale_candidate() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(candidate_row_for("cand1")));
        let stale = Ok(Some(candidate_row_for("cand2")));
        assert!(matches!(
            candidate_view(true, Some(&matching), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(true, Some(&Ok(None)), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(false, Some(&stale), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(false, Some(&matching), None),
            View::Wait
        ));
        match candidate_view(false, Some(&matching), Some("cand1")) {
            View::Ready(Some(candidate)) => assert_eq!(candidate.id, "cand1"),
            View::Ready(None) => panic!("matching candidate must be ready"),
            View::Wait => panic!("matching candidate must not wait"),
            View::Fail(_) => panic!("matching candidate must not fail"),
        }
        assert!(matches!(
            candidate_view(false, Some(&Ok(None)), Some("cand9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            candidate_view(false, Some(&failed), Some("cand1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            candidate_view(false, None, Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            candidate_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            candidate_view(true, Some(&failed), Some("cand1")),
            View::Wait
        ));
    }

    #[test]
    fn requisition_view_hides_pending_and_stale_requisition() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(req("open", Some(true), Some(true), Some(true), Some(true))));
        let mut stale_req = req("open", Some(true), Some(true), Some(true), Some(true));
        stale_req.id = "req2".to_owned();
        let stale = Ok(Some(stale_req));
        assert!(matches!(
            requisition_view(true, Some(&matching), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(true, Some(&Ok(None)), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(false, Some(&stale), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(false, Some(&matching), None),
            View::Wait
        ));
        match requisition_view(false, Some(&matching), Some("req1")) {
            View::Ready(Some(req)) => assert_eq!(req.id, "req1"),
            View::Ready(None) => panic!("matching requisition must be ready"),
            View::Wait => panic!("matching requisition must not wait"),
            View::Fail(_) => panic!("matching requisition must not fail"),
        }
        assert!(matches!(
            requisition_view(false, Some(&Ok(None)), Some("req9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            requisition_view(false, Some(&failed), Some("req1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            requisition_view(false, None, Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            requisition_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            requisition_view(true, Some(&failed), Some("req1")),
            View::Wait
        ));
    }

    #[test]
    fn requisition_detail_view_hides_pending_and_stale_and_surfaces_denial() {
        use super::View;
        use crate::port::{RecruitError, RequisitionDetail};
        let detail = |id: &str| RequisitionDetail {
            requisition: Requisition {
                id: id.to_owned(),
                ..req("open", Some(true), Some(true), Some(true), Some(true))
            },
            events: Vec::new(),
        };
        let matching = Ok(Some(detail("req1")));
        let stale = Ok(Some(detail("req2")));
        assert!(matches!(
            super::requisition_detail_view(true, Some(&matching), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            super::requisition_detail_view(false, Some(&stale), Some("req1")),
            View::Wait
        ));
        assert!(matches!(
            super::requisition_detail_view(false, Some(&matching), None),
            View::Wait
        ));
        match super::requisition_detail_view(false, Some(&matching), Some("req1")) {
            View::Ready(Some(found)) => assert_eq!(found.requisition.id, "req1"),
            View::Ready(None) => panic!("matching requisition detail must be ready"),
            View::Wait => panic!("matching requisition detail must not wait"),
            View::Fail(_) => panic!("matching requisition detail must not fail"),
        }
        assert!(matches!(
            super::requisition_detail_view(false, Some(&Ok(None)), Some("req9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            super::requisition_detail_view(true, Some(&failed), Some("req1")),
            View::Wait
        ));
        match super::requisition_detail_view(false, Some(&failed), Some("req1")) {
            View::Fail(error) => {
                assert_eq!(*error, RecruitError::Forbidden);
                assert!(!super::retryable(error));
                let line = super::error_line(error);
                assert!(line.contains("Access denied"), "{line}");
                assert!(!line.contains("Sign-in required"), "{line}");
            }
            View::Ready(_) => panic!("denied requisition detail must fail"),
            View::Wait => panic!("denied requisition detail must not wait"),
        }
    }

    #[test]
    fn candidate_privacy_view_hides_pending_and_stale_privacy() {
        use super::View;
        use crate::port::RecruitError;
        let all = (Some(true), Some(true), Some(true), Some(true));
        let matching = Ok(Some(privacy("active", false, all, None)));
        let mut stale_privacy = privacy("active", false, all, None);
        stale_privacy.id = "cand2".to_owned();
        let stale = Ok(Some(stale_privacy));
        assert!(matches!(
            candidate_privacy_view(true, Some(&matching), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(false, Some(&stale), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(false, Some(&matching), None),
            View::Wait
        ));
        match candidate_privacy_view(false, Some(&matching), Some("cand1")) {
            View::Ready(Some(privacy)) => assert_eq!(privacy.id, "cand1"),
            View::Ready(None) => panic!("matching privacy must be ready"),
            View::Wait => panic!("matching privacy must not wait"),
            View::Fail(_) => panic!("matching privacy must not fail"),
        }
        assert!(matches!(
            candidate_privacy_view(false, Some(&Ok(None)), Some("cand9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            candidate_privacy_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            candidate_privacy_view(true, Some(&failed), Some("cand1")),
            View::Wait
        ));
        assert!(matches!(
            candidate_privacy_view(false, None, Some("cand1")),
            View::Wait
        ));
    }

    #[test]
    fn candidate_privacy_record_forbidden_fails_closed_without_retry() {
        use super::View;
        use crate::port::RecruitError;
        assert!(candidate_privacy_record_section_ok("overview"));
        assert!(candidate_privacy_record_section_ok(""));
        assert!(!candidate_privacy_record_section_ok("history"));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            candidate_privacy_view(true, Some(&failed), Some("cand1")),
            View::Wait
        ));
        match candidate_privacy_view(false, Some(&failed), Some("cand1")) {
            View::Fail(error) => {
                assert_eq!(*error, RecruitError::Forbidden);
                let line = super::error_line(error);
                assert!(line.contains("Access denied"), "{line}");
                assert!(!line.contains("Sign-in required"), "{line}");
                assert!(!super::retryable(error));
            }
            View::Ready(_) => panic!("forbidden privacy must not render record"),
            View::Wait => panic!("settled forbidden privacy must not wait"),
        }
    }

    #[test]
    fn application_view_hides_pending_and_stale_application() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(detail("applied", None, Some(true), None, None)));
        let mut stale_detail = detail("applied", None, Some(true), None, None);
        stale_detail.application.id = "a2".to_owned();
        let stale = Ok(Some(stale_detail));
        assert!(matches!(
            application_view(true, Some(&matching), Some("a1")),
            View::Wait
        ));
        assert!(matches!(
            application_view(false, Some(&stale), Some("a1")),
            View::Wait
        ));
        assert!(matches!(
            application_view(false, Some(&matching), None),
            View::Wait
        ));
        match application_view(false, Some(&matching), Some("a1")) {
            View::Ready(Some(found)) => assert_eq!(found.application.id, "a1"),
            View::Ready(None) => panic!("matching application must be ready"),
            View::Wait => panic!("matching application must not wait"),
            View::Fail(_) => panic!("matching application must not fail"),
        }
        assert!(matches!(
            application_view(false, Some(&Ok(None)), Some("a9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            application_view(false, Some(&failed), Some("a1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            application_view(true, Some(&matching), None),
            View::Wait
        ));
        assert!(matches!(
            application_view(false, Some(&failed), None),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            application_view(true, Some(&failed), Some("a1")),
            View::Wait
        ));
    }

    #[test]
    fn offer_state_scoped_to_current_selection() {
        let current = selected_detail(None);
        let mut stale = selected_detail(None);
        stale.application.id = "a2".to_owned();
        let draft = super::OfferCreateDraft {
            application_id: "a1".to_owned(),
            application_version: 4,
            currency: "THB".to_owned(),
            base_amount: "45000".to_owned(),
            start_date: "2027-01-04".to_owned(),
            expires_on: "2027-01-11".to_owned(),
            terms: "Twelve-month contract".to_owned(),
            key: "k1".to_owned(),
        };
        let receipt = super::OfferReceipt {
            id: "talent-offer-k1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            handoff_id: None,
        };
        assert_eq!(
            super::offer_saved_for(Some(&current), Some(&draft), &receipt),
            Some(receipt.clone())
        );
        assert_eq!(super::offer_saved_for(Some(&stale), Some(&draft), &receipt), None);
        assert_eq!(super::offer_saved_for(None, Some(&draft), &receipt), None);
        assert_eq!(
            super::offer_error_for(
                Some(&current),
                Some(&draft),
                &super::RecruitError::Forbidden
            ),
            Some(super::RecruitError::Forbidden)
        );
        assert_eq!(
            super::offer_error_for(
                Some(&stale),
                Some(&draft),
                &super::RecruitError::Forbidden
            ),
            None
        );
        assert_eq!(
            super::offer_error_for(None, Some(&draft), &super::RecruitError::Forbidden),
            None
        );
        let with_offer = selected_detail(Some(offer_row("draft", "user-1")));
        let mut other_offer = selected_detail(Some(offer_row("draft", "user-1")));
        other_offer.offer.as_mut().unwrap().id = "talent-offer-9".to_owned();
        let change = super::OfferChangeDraft {
            offer_id: "talent-offer-1".to_owned(),
            action: super::OfferAction::Approve,
            expected_version: 2,
            reason: "Ready".to_owned(),
            acceptance_evidence: None,
            key: "k2".to_owned(),
        };
        let change_receipt = super::OfferReceipt {
            id: "talent-offer-1".to_owned(),
            status: "approved".to_owned(),
            version: 3,
            handoff_id: None,
        };
        assert_eq!(
            super::offer_change_saved_for(Some(&with_offer), Some(&change), &change_receipt),
            Some(change_receipt.clone())
        );
        assert_eq!(
            super::offer_change_saved_for(Some(&other_offer), Some(&change), &change_receipt),
            None
        );
        assert_eq!(
            super::offer_change_saved_for(Some(&current), Some(&change), &change_receipt),
            None
        );
        assert_eq!(
            super::offer_change_error_for(
                Some(&with_offer),
                Some(&change),
                &super::RecruitError::Forbidden
            ),
            Some(super::RecruitError::Forbidden)
        );
        assert_eq!(
            super::offer_change_error_for(
                Some(&other_offer),
                Some(&change),
                &super::RecruitError::Forbidden
            ),
            None
        );
        assert_eq!(
            super::offer_change_error_for(
                None,
                Some(&change),
                &super::RecruitError::Forbidden
            ),
            None
        );
    }

    #[test]
    fn voluntary_reassign_needs_a_listed_owner() {
        let mut seen = detail("offered", None, Some(true), Some("user-2"), Some("user-1"));
        assert!(!legal_actions_for(&seen).contains(&ApplicationAction::Reassign));
        seen.owners = vec![Owner {
            id: "user-2".to_owned(),
            name: "Recruiter".to_owned(),
        }];
        assert!(legal_actions_for(&seen).contains(&ApplicationAction::Reassign));
        assert!(super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-2",
            "",
            ""
        ));
        assert!(!super::change_submit_ok(
            &seen,
            ApplicationAction::Reassign,
            "Owner left the company",
            "user-9",
            "",
            ""
        ));
    }

    fn privacy(
        status: &str,
        hold: bool,
        flags: (Option<bool>, Option<bool>, Option<bool>, Option<bool>),
        purchase: Option<PrivacyPurchase>,
    ) -> CandidatePrivacy {
        CandidatePrivacy {
            id: "cand1".to_owned(),
            status: status.to_owned(),
            version: 3,
            retention_until: "2028-01-01".to_owned(),
            privacy_hold: hold,
            can_hold: flags.0,
            can_release: flags.1,
            can_withdraw: flags.2,
            can_erase: flags.3,
            history: Vec::new(),
            purchase,
        }
    }

    #[test]
    fn legal_privacy_actions_follow_role_state_and_package_gates() {
        use PrivacyAction::{Erase, Hold, Release, Withdraw};
        let all = (Some(true), Some(true), Some(true), Some(true));
        assert_eq!(
            legal_privacy_actions(&privacy("active", false, all, None)),
            vec![Hold, Withdraw]
        );
        assert_eq!(
            legal_privacy_actions(&privacy("active", true, all, None)),
            vec![Release, Withdraw]
        );
        assert_eq!(
            legal_privacy_actions(&privacy("withdrawn", false, all, None)),
            vec![Hold, Erase]
        );
        assert_eq!(
            legal_privacy_actions(&privacy("withdrawn", true, all, None)),
            vec![Release]
        );
        assert!(legal_privacy_actions(&privacy("erased", false, all, None)).is_empty());
        let none = (None, None, None, None);
        assert!(legal_privacy_actions(&privacy("active", false, none, None)).is_empty());
        let denied = (Some(false), Some(false), Some(false), Some(false));
        assert!(legal_privacy_actions(&privacy("active", false, denied, None)).is_empty());
        let settle_only = PrivacyPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
            revision: "r1".to_owned(),
        };
        assert_eq!(
            legal_privacy_actions(&privacy("active", false, all, Some(settle_only))),
            vec![Withdraw]
        );
        let history_only = PrivacyPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
            revision: "r1".to_owned(),
        };
        assert_eq!(
            legal_privacy_actions(&privacy("active", false, all, Some(history_only))),
            vec![Hold]
        );
        let neither = PrivacyPurchase {
            new_work: true,
            settle_existing: false,
            history: false,
            revision: "r1".to_owned(),
        };
        assert!(legal_privacy_actions(&privacy("active", false, all, Some(neither))).is_empty());
    }

    #[test]
    fn privacy_labels_notes_and_reason_bounds() {
        use PrivacyAction::{Erase, Hold, Release, Withdraw};
        assert_eq!(privacy_status_label("active"), "Active");
        assert_eq!(privacy_status_label("withdrawn"), "Withdrawn");
        assert_eq!(privacy_status_label("erased"), "Erased");
        assert_eq!(privacy_status_label("custom"), "custom");
        assert_eq!(privacy_action_label(Hold), "Preserve candidate contact");
        assert_eq!(
            privacy_action_label(Release),
            "Release candidate preservation hold"
        );
        assert_eq!(privacy_action_label(Withdraw), "Withdraw recruitment processing");
        assert_eq!(
            privacy_action_label(Erase),
            "Independently erase withdrawn contact"
        );
        assert!(privacy_action_note(Erase).contains("erases recruitment contact"));
        assert!(privacy_action_note(Hold).contains("authorized obligation"));
        assert!(!privacy_ok("short"));
        assert!(!privacy_ok("1234567"));
        assert!(privacy_ok("12345678"));
        assert!(privacy_ok("  Independent privacy review  "));
        assert!(!privacy_ok(&"x".repeat(2001)));
        assert!(privacy_ok(&"x".repeat(2000)));
        let key = privacy_change_key().expect("privacy change key");
        assert!(key.starts_with("rec-privacy-change-"));
        assert!((8..=180).contains(&key.len()));
        let event = PrivacyEvent {
            id: "ev1".to_owned(),
            action: "hold".to_owned(),
            candidate_version: 2,
            created_at: 1760000000000,
        };
        assert_eq!(
            privacy_event_line(&event),
            "Revision 2 · Preserve candidate contact · 2025-10-09T08:53:20.000Z"
        );
        let unknown = PrivacyEvent {
            action: String::new(),
            ..event
        };
        assert!(privacy_event_line(&unknown).contains("Privacy decision"));
    }

    #[test]
    fn privacy_event_time_is_iso_utc_milliseconds() {
        assert_eq!(super::privacy_time_label(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            super::privacy_time_label(1_700_000_000_000),
            "2023-11-14T22:13:20.000Z"
        );
        assert_eq!(
            super::privacy_time_label(1_760_000_000_123),
            "2025-10-09T08:53:20.123Z"
        );
        assert_eq!(super::privacy_time_label(-1), "-1");
    }

    #[test]
    fn privacy_retry_shows_only_when_draft_held_and_error_retryable() {
        use crate::port::RecruitError;
        assert!(super::held_uncertain(
            true,
            Some(&RecruitError::Unavailable("down".to_owned()))
        ));
        assert!(super::held_uncertain(
            true,
            Some(&RecruitError::Unauthorized)
        ));
        assert!(!super::held_uncertain(
            true,
            Some(&RecruitError::Forbidden)
        ));
        assert!(!super::held_uncertain(
            true,
            Some(&RecruitError::Conflict("stale".to_owned()))
        ));
        assert!(!super::held_uncertain(
            false,
            Some(&RecruitError::Unavailable("down".to_owned()))
        ));
        assert!(!super::held_uncertain(true, None));
    }

    fn doc_context() -> ApplicationDocumentContext {
        ApplicationDocumentContext {
            candidate_id: Some("cand1".to_owned()),
            candidate_version: Some(3),
            can_read_documents: None,
            can_manage_documents: Some(true),
            offer_documents_editable: Some(true),
            candidate_settle_existing: None,
            offer_settle_existing: None,
        }
    }

    fn doc_link(state: &str, source: Option<&str>, preview: bool) -> DocumentLink {
        DocumentLink {
            id: "link1".to_owned(),
            filename: "cv.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Some(2048),
            source_state: source.map(str::to_owned),
            link_state: state.to_owned(),
            preview_available: preview,
            created_at: 1,
            expires_at: 2,
        }
    }

    fn doc_page(state: &str, source: &str) -> DocumentPage {
        DocumentPage {
            items: vec![DocumentSet {
                id: "set1".to_owned(),
                state: state.to_owned(),
                required_count: 0,
                expected_target_version: 3,
                links: vec![doc_link("draft", Some(source), true)],
            }],
        }
    }

    #[test]
    fn document_gates_follow_manage_facts_and_purchases() {
        let mut ctx = doc_context();
        assert!(can_read_candidate_documents(&ctx));
        assert!(can_manage_candidate_documents(&ctx));
        ctx.candidate_settle_existing = Some(false);
        assert!(can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.candidate_settle_existing = Some(true);
        ctx.can_manage_documents = Some(false);
        assert!(!can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.can_read_documents = Some(true);
        assert!(can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.can_read_documents = Some(false);
        ctx.can_manage_documents = Some(true);
        assert!(!can_read_candidate_documents(&ctx));
        assert!(!can_manage_candidate_documents(&ctx));
        ctx.can_read_documents = None;
        ctx.can_manage_documents = None;
        assert!(!can_read_candidate_documents(&ctx));
        let mut ctx = doc_context();
        ctx.candidate_id = None;
        assert!(!can_read_candidate_documents(&ctx));
        ctx.candidate_id = Some("cand1".to_owned());
        ctx.candidate_version = Some(0);
        assert!(!can_read_candidate_documents(&ctx));
    }

    #[test]
    fn offer_document_gates_follow_editable_fact_and_offer() {
        let detail = selected_detail(Some(offer_row("accepted", "creator-1")));
        let mut ctx = doc_context();
        assert!(can_read_offer_documents(&ctx, &detail));
        assert!(can_manage_offer_documents(&ctx, &detail));
        ctx.offer_documents_editable = Some(false);
        assert!(can_read_offer_documents(&ctx, &detail));
        assert!(!can_manage_offer_documents(&ctx, &detail));
        ctx.offer_documents_editable = Some(true);
        ctx.offer_settle_existing = Some(false);
        assert!(!can_manage_offer_documents(&ctx, &detail));
        ctx.offer_settle_existing = None;
        ctx.can_manage_documents = Some(false);
        assert!(!can_read_offer_documents(&ctx, &detail));
        let empty = selected_detail(None);
        let ctx = doc_context();
        assert!(!can_read_offer_documents(&ctx, &empty));
    }

    fn hire_workspace_fixture(
        with_group: bool,
        can_create: bool,
        with_person: bool,
    ) -> HireWorkspace {
        HireWorkspace {
            company_id: "co1".to_owned(),
            handoff: HireWorkspaceHandoff {
                id: "hand-1".to_owned(),
                application_id: Some("app1".to_owned()),
                offer_version: 4,
                candidate_version: 3,
                legal_name: "Jane Doe".to_owned(),
                email: "jane.doe@example.com".to_owned(),
                job_title: "Engineer".to_owned(),
                currency: "THB".to_owned(),
                base_amount_minor: 6500000,
                start_date: "2027-03-01".to_owned(),
            },
            receipt: None,
            pay_groups: if with_group {
                vec![HirePayGroupOption {
                    id: "pg-1".to_owned(),
                    name: "Monthly".to_owned(),
                    currency: "THB".to_owned(),
                    frequency: "monthly".to_owned(),
                }]
            } else {
                Vec::new()
            },
            people: if with_person {
                vec![HirePersonMatch {
                    id: "person-1".to_owned(),
                    legal_name: "Jane Doe".to_owned(),
                    version: 2,
                    status: "active".to_owned(),
                    merged_into_id: None,
                }]
            } else {
                Vec::new()
            },
            can_consume: true,
            can_create_pay_group: Some(can_create),
            purchase: None,
        }
    }

    fn hire_pg_form() -> HirePayGroupForm {
        HirePayGroupForm {
            name: "Monthly salaries".to_owned(),
            country_code: "TH".to_owned(),
            currency: "THB".to_owned(),
            frequency: "monthly".to_owned(),
            timezone: String::new(),
            overtime_bps: String::new(),
            proration_method: String::new(),
        }
    }

    fn hire_consume_form() -> HireConsumeForm {
        HireConsumeForm {
            pay_group_id: "pg-1".to_owned(),
            country_code: "TH".to_owned(),
            reconcile_person_id: String::new(),
            evidence_ref: "signed offer and HR review".to_owned(),
        }
    }

    #[test]
    fn hire_workspace_gates_follow_receipt_purchase_and_groups() {
        let no_group = hire_workspace_fixture(false, true, false);
        assert!(can_create_hire_pay_group(&no_group));
        assert!(can_consume_hire_handoff(&no_group));
        let grouped = hire_workspace_fixture(true, true, false);
        assert!(!can_create_hire_pay_group(&grouped));
        assert!(can_consume_hire_handoff(&grouped));
        let mut consumed = hire_workspace_fixture(false, true, false);
        consumed.receipt = Some(HireReceipt {
            id: "r1".to_owned(),
            person_id: "p1".to_owned(),
            engagement_id: "e1".to_owned(),
            compensation_id: "c1".to_owned(),
            source_offer_version: 4,
            source_candidate_version: 3,
            created_at: 1,
        });
        assert!(!can_create_hire_pay_group(&consumed));
        assert!(!can_consume_hire_handoff(&consumed));
        let mut no_work = hire_workspace_fixture(false, true, false);
        no_work.purchase = Some(HirePurchase {
            new_work: false,
            settle_existing: true,
            history: true,
            revision: "r1".to_owned(),
        });
        assert!(!can_create_hire_pay_group(&no_work));
        assert!(!can_consume_hire_handoff(&no_work));
    }

    #[test]
    fn hire_workspace_view_hides_pending_and_stale_workspace() {
        use super::View;
        use crate::port::RecruitError;
        let matching = Ok(Some(hire_workspace_fixture(false, true, false)));
        let mut stale_workspace = hire_workspace_fixture(false, true, false);
        stale_workspace.handoff.id = "hand-2".to_owned();
        let stale = Ok(Some(stale_workspace));
        assert!(matches!(
            hire_workspace_view(true, Some(&matching), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(true, Some(&Ok(None)), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(false, Some(&stale), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(false, Some(&matching), None),
            View::Wait
        ));
        match hire_workspace_view(false, Some(&matching), Some("hand-1")) {
            View::Ready(Some(workspace)) => assert_eq!(workspace.handoff.id, "hand-1"),
            View::Ready(None) => panic!("matching workspace must be ready"),
            View::Wait => panic!("matching workspace must not wait"),
            View::Fail(_) => panic!("matching workspace must not fail"),
        }
        assert!(matches!(
            hire_workspace_view(false, Some(&Ok(None)), Some("hand-9")),
            View::Ready(None)
        ));
        let failed = Err(RecruitError::Forbidden);
        assert!(matches!(
            hire_workspace_view(false, Some(&failed), Some("hand-1")),
            View::Fail(error) if *error == RecruitError::Forbidden
        ));
        assert!(matches!(
            hire_workspace_view(true, Some(&failed), Some("hand-1")),
            View::Wait
        ));
        assert!(matches!(
            hire_workspace_view(false, None, Some("hand-1")),
            View::Wait
        ));
    }

    #[test]
    fn hire_pay_group_and_consume_plans_reuse_held_keys() {
        let no_group = hire_workspace_fixture(false, true, false);
        let form = hire_pg_form();
        let draft = plan_hire_pay_group_create(&None, &no_group, &form).expect("pg draft");
        assert!(draft.key.starts_with("rec-hire-pay-group-"));
        let again = plan_hire_pay_group_create(&Some(draft.clone()), &no_group, &form)
            .expect("pg held reuse");
        assert_eq!(again.key, draft.key);
        let mut changed = form.clone();
        changed.name = "Weekly salaries".to_owned();
        let reminted = plan_hire_pay_group_create(&Some(draft.clone()), &no_group, &changed)
            .expect("pg remint");
        assert_ne!(reminted.key, draft.key);
        let mut bad = form.clone();
        bad.frequency = "daily".to_owned();
        assert!(plan_hire_pay_group_create(&None, &no_group, &bad).is_none());
        let grouped = hire_workspace_fixture(true, true, false);
        assert!(plan_hire_pay_group_create(&None, &grouped, &form).is_none());
        let consume_form = hire_consume_form();
        assert!(plan_hire_consume(&None, &grouped, &consume_form).is_some());
        let draft = plan_hire_consume(&None, &grouped, &consume_form).expect("consume draft");
        assert!(draft.key.starts_with("rec-hire-consume-"));
        assert_eq!(draft.req.expected_offer_version, 4);
        assert_eq!(draft.req.expected_candidate_version, 3);
        let again = plan_hire_consume(&Some(draft.clone()), &grouped, &consume_form)
            .expect("consume held reuse");
        assert_eq!(again.key, draft.key);
        let with_person = hire_workspace_fixture(true, true, true);
        assert!(plan_hire_consume(&None, &with_person, &consume_form).is_none());
        let mut reconciled = consume_form.clone();
        reconciled.reconcile_person_id = "person-1".to_owned();
        let draft =
            plan_hire_consume(&None, &with_person, &reconciled).expect("reconciled draft");
        assert_eq!(draft.req.reconcile_person_id.as_deref(), Some("person-1"));
        assert_eq!(draft.req.expected_person_version, Some(2));
    }

    #[test]
    fn hire_delivery_notice_requires_accepted_locked_offer() {
        let detail = selected_detail(Some(offer_row("accepted", "creator-1")));
        let mut ctx = doc_context();
        ctx.offer_documents_editable = Some(false);
        assert!(hire_delivery_notice(&ctx, &detail).is_some());
        assert!(hire_delivery_notice(&ctx, &detail)
            .is_some_and(|note| note.contains("Offer files remain read only")));
        ctx.offer_documents_editable = Some(true);
        assert!(hire_delivery_notice(&ctx, &detail).is_none());
        ctx.offer_documents_editable = Some(false);
        let draft = selected_detail(Some(offer_row("draft", "creator-1")));
        assert!(hire_delivery_notice(&ctx, &draft).is_none());
    }

    #[test]
    fn document_descriptions_cover_every_purpose() {
        assert!(candidate_document_description("cv").contains("CV"));
        assert!(candidate_document_description("portfolio").contains("portfolio"));
        assert!(candidate_document_description("work_sample").contains("work sample"));
        assert!(candidate_document_description("background_document").contains("background"));
        assert!(candidate_document_visibility("background_document").contains("Restricted"));
        assert!(candidate_document_visibility("cv").is_empty());
        assert_eq!(candidate_document_description("unknown"), "");
    }

    #[test]
    fn candidate_rows_follow_candidate_facts() {
        let candidate = Candidate {
            id: "cand1".to_owned(),
            name: "Jane Doe".to_owned(),
            email: "jane.doe@example.com".to_owned(),
            phone: None,
            retention_until: "2028-01-01".to_owned(),
            status: "active".to_owned(),
            version: 3,
            updated_at: 5,
        };
        let row = candidate_row(&candidate);
        assert_eq!(row.id, "cand1");
        assert_eq!(row.title, "Jane Doe");
        assert_eq!(row.sub, "Active · jane.doe@example.com");
        assert_eq!(row.amount, "2028-01-01");
        let erased = Candidate {
            status: "erased".to_owned(),
            ..candidate
        };
        let row = candidate_row(&erased);
        assert_eq!(row.id, "cand1");
        assert_eq!(row.title, "Erased candidate");
        assert_eq!(row.sub, "Erased");
        assert_eq!(row.amount, "2028-01-01");
    }

    #[test]
    fn document_lines_and_open_gates_follow_link_states() {
        let ready = DocumentLink {
            link_state: "bound".to_owned(),
            ..doc_link("bound", Some("available"), true)
        };
        assert!(ready.ready());
        assert!(document_active(&ready));
        assert!(document_preview_ok(&ready));
        assert!(document_download_ok(&ready));
        let withdrawn = doc_link("withdrawn", Some("available"), true);
        assert!(!document_active(&withdrawn));
        assert!(!document_preview_ok(&withdrawn));
        assert!(!document_download_ok(&withdrawn));
        let scanning = doc_link("draft", Some("scan_pending"), false);
        assert!(document_active(&scanning));
        assert!(!document_preview_ok(&scanning));
        assert!(!document_download_ok(&scanning));
        let page = doc_page("draft", "available");
        let lines = document_lines(&page);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("cv.pdf"));
        assert!(lines[0].contains("application/pdf"));
        assert!(lines[0].contains("2 KB"));
        assert_eq!(size_text(None), "—");
        assert_eq!(size_text(Some(-1)), "—");
        assert_eq!(size_text(Some(512)), "512 B");
        assert!(size_text(Some(2 * 1024 * 1024)).contains("MB"));
    }

    #[test]
    fn document_bind_gate_requires_available_draft_links() {
        assert_eq!(
            can_bind_document_set(&doc_page("draft", "available")),
            Some("set1".to_owned())
        );
        assert_eq!(can_bind_document_set(&doc_page("draft", "scan_pending")), None);
        assert_eq!(can_bind_document_set(&doc_page("bound", "available")), None);
        let empty = DocumentPage {
            items: vec![DocumentSet {
                links: Vec::new(),
                ..doc_page("draft", "available").items.into_iter().next().unwrap()
            }],
        };
        assert_eq!(can_bind_document_set(&empty), None);
    }

    #[test]
    fn plan_document_add_and_bind_reuse_keys_for_same_input() {
        let file = UploadFile::new(
            "cv.pdf".to_owned(),
            "application/pdf".to_owned(),
            vec![1, 2, 3],
        )
        .expect("document file");
        let planned =
            plan_document_add(&None, "cand1", "cv", 3, &file).expect("valid document add");
        assert!(planned.key.starts_with("rec-document-add-"));
        let replayed =
            plan_document_add(&Some(planned.clone()), "cand1", "cv", 3, &file)
                .expect("replayed add");
        assert_eq!(replayed.key, planned.key);
        let other_purpose =
            plan_document_add(&Some(planned.clone()), "cand1", "portfolio", 3, &file)
                .expect("other purpose");
        assert_ne!(other_purpose.key, planned.key);
        assert!(plan_document_add(&None, "", "cv", 3, &file).is_none());
        assert!(plan_document_add(&None, "cand1", "cv", 0, &file).is_none());
        assert!(plan_document_add(&None, "cand1", "", 3, &file).is_none());
        let oversized = UploadFile {
            name: "cv.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: std::sync::Arc::new(vec![0u8; 10_485_761]),
        };
        assert!(plan_document_add(&None, "cand1", "cv", 3, &oversized).is_none());
        let page = doc_page("draft", "available");
        let bind = plan_document_bind(&None, &page, "cand1", "cv", 3).expect("valid bind");
        assert_eq!(bind.set_id, "set1");
        assert!(bind.key.starts_with("rec-document-bind-"));
        let replayed_bind =
            plan_document_bind(&Some(bind.clone()), &page, "cand1", "cv", 3).expect("replayed bind");
        assert_eq!(replayed_bind.key, bind.key);
        assert!(plan_document_bind(&None, &doc_page("draft", "scan_pending"), "cand1", "cv", 3).is_none());
        assert!(plan_document_bind(&None, &page, "cand1", "portfolio", 3).is_some());
        let add_key = document_add_key().expect("add key");
        let bind_key = document_bind_key().expect("bind key");
        assert!((8..=180).contains(&add_key.len()));
        assert!((8..=180).contains(&bind_key.len()));
        assert_eq!(candidate_document_label("cv"), "CV / résumé");
        assert_eq!(candidate_document_label("background_document"), "Background document");
        assert_eq!(candidate_document_label("unknown"), "Document");
    }
}
