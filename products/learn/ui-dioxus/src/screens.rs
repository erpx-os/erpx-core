pub use crate::assignments::{ActionHandlers, AssignHandlers, AssignmentList, AssignmentRecord, AssignmentRecordPane, AssignmentRecordPaneSection, AssignmentRecordSection, BenefitHandlers, ChangeDraft, ConsumeDraft, EnrollDraft, EnrollHandlers, LearnAssignmentDraft, MineList, Progress, RevokeDraft, RevokeHandlers, actions_for, actions_for_purchased, assignment_matches, assignment_queue_merge, assignment_queue_query_of, assignment_row, assignment_rows, attachment_ids_of, benefit_code_of, benefit_continuation_href, can_check_eligibility, can_check_eligibility_purchased, can_consume, can_consume_purchased, can_enroll, can_enroll_purchased, can_revoke, can_revoke_purchased, change_ok, change_resumable, change_stale, consume_resumable, consume_stale, course_assignments, course_progress, day_ms, due_ok, effective_pick, effective_pick_purchased, election_ok, eligibility_ok, enroll_ok, enroll_resumable, enroll_stale, filter_assignments, learn_assignment_dirty, next_up, plan_consume, plan_consume_purchased, plan_draft, plan_draft_purchased, plan_eligibility, plan_eligibility_purchased, plan_enroll, plan_enroll_purchased, plan_revoke, plan_revoke_purchased, progress_of, progress_text, revoke_ok, revoke_resumable, revoke_stale, score_bps_of, search_assignments, state_label, states_of};
pub use crate::courses::{CourseChangeDraft, CourseCreateDraft, CourseCreateHandlers, CourseList, CourseRecord, CourseRecordPane, CourseRecordPaneSection, CourseRecordSection, CourseReviewHandlers, LearnCourseDraft, assign_course_of, can_create_course, can_create_course_purchased, course_actions_for, course_actions_for_purchased, course_change_ok, course_change_resumable, course_change_stale, course_create_list_refresh, course_create_ok, course_matches, course_row, course_rows, create_resumable, create_stale, duration_of, filter_courses, learn_course_dirty, plan_course_change, plan_course_change_purchased, plan_create_course, plan_create_course_purchased, published_courses, record_section};
pub use crate::documents::{DocRetry, DocumentAddDraft, DocumentBindDraft, DocumentManageHandlers, DocumentManageView, can_bind_document_set, can_manage_certificate_documents, can_manage_course_documents, can_read_certificate_documents, can_read_certificate_documents_purchased, can_read_course_documents, can_read_course_documents_purchased, certificate_doc_target_at, course_doc_target, course_doc_target_at, doc_add_resumable, doc_add_stale, doc_bind_resumable, doc_bind_stale, doc_retry_action, doc_target_version, document_active, document_download_ok, document_lines, document_preview_ok, plan_document_add, plan_document_bind, size_text};
pub use crate::home::{LearnHome, LearnIndex};
pub use crate::metrics::{EVIDENCE_LIMIT, breakdown_label, can_read_evidence, effective_breakdown, evidence_cursor_for, evidence_has_more, evidence_line, evidence_lines, evidence_page_rows, metric_allowed, metric_breakdowns_for, metric_lines, metric_title, next_evidence_cursor, plan_evidence_detail, plan_evidence_search, plan_metric, plan_metric_purchased};
pub use crate::shared::{LearnGuard, Row, View, dur_text, error_line, learn_scope, pick_blocked, port_scope, replay_held, retryable, scoped_view, score_text, settle_scope, submit_busy, view};
pub use crate::work_role::{ChooseWorkRole, WorkRoleChoices, WorkRoleOption, WorkRoleView, work_role_access_label, work_role_launch_action, work_role_launch_path, work_role_view};
pub use crate::workers::{LearnerRecord, LearnerRecordPane, LearnerRecordPaneSection, LearnerSettings, WorkerCancelDraft, WorkerForm, WorkerMode, WorkerModeHandlers, WorkerPrepareDraft, WorkerPreviewState, WorkerSearchHandlers, WorkerSource, WorkerSubmitDraft, can_cancel_worker, can_link, can_prepare, can_preview_worker, can_submit_worker, effective_at_ms, learn_learner_dirty, plan_cancel, plan_prepare, plan_submit, readiness_text, review_selection, same_company, worker_cancel_resumable, worker_create_ok, worker_link_ok, worker_modes_for, worker_placement_request, worker_prepare_resumable, worker_preview_state, worker_reason_ok, worker_selection_changed, worker_source_of, worker_submit_resumable};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use dioxus::prelude::*;
    use crate::documents::documents_block;
    use crate::metrics::purchases_state;
    use crate::port::{
        ASSIGNMENT_QUEUE_DEFAULT_LIMIT, Assignment, AssignmentAction, AssignmentDetail,
        AssignmentPage, AssignmentQueueCursor, CAP_ASSIGNMENTS, CAP_CERTIFICATES, CAP_COURSES,
        CAP_LEARNER_REF, CAP_RESULTS, Certificate, Course, CourseAction, CoursePage,
        DocumentLink, DocumentPage, EligibilityFacts, EvidenceRow, ExecutiveMetricKind, Handoff,
        LearnError, LearnPort, MetricBreakdown, Person, PurchaseControl, PurchaseControls,
        UploadFile, WorkerAccount, WorkerEngagement, WorkerNamed, WorkerPersonRef,
        WorkerPlacement, WorkerPlacementRequest, WorkerPrepare, WorkerPreview, WorkerProfile,
        WorkerSelection, WorkerView, WorkspaceAccess,
    };

    fn ctl(new_work: bool, settle_existing: bool) -> PurchaseControl {
        PurchaseControl {
            new_work,
            settle_existing,
            history: true,
            revision: "rev-1".to_owned(),
        }
    }

    fn granted() -> PurchaseControls {
        [
            (CAP_COURSES, ctl(true, true)),
            (CAP_ASSIGNMENTS, ctl(true, true)),
            (CAP_RESULTS, ctl(true, true)),
            (CAP_CERTIFICATES, ctl(true, true)),
            (CAP_LEARNER_REF, ctl(true, true)),
        ]
        .into_iter()
        .map(|(cap, control)| (cap.to_owned(), control))
        .collect()
    }

    fn with_cap(cap: &str, control: PurchaseControl) -> PurchaseControls {
        let mut map = granted();
        map.insert(cap.to_owned(), control);
        map
    }

    fn without_cap(cap: &str) -> PurchaseControls {
        let mut map = granted();
        map.remove(cap);
        map
    }

    fn detail(state: &str, required_for: &str, own: bool, review: bool) -> AssignmentDetail {
        AssignmentDetail {
            assignment: Assignment {
                id: "a1".to_owned(),
                course_id: "c1".to_owned(),
                course_title: "Safety basics".to_owned(),
                learner_name: "Niran".to_owned(),
                due_date: "2026-01-15".to_owned(),
                state: state.to_owned(),
                score_bps: None,
            },
            attendance: String::new(),
            result_evidence: String::new(),
            completion_reason: String::new(),
            required_for: required_for.to_owned(),
            history: Vec::new(),
            handoff: None,
            certificate: None,
            benefit_code: None,
            version: 2,
            learner_id: if own { "p1".to_owned() } else { "p2".to_owned() },
            learner_eligible: true,
            can_write: true,
            can_review: review,
            can_read_documents: true,
            can_manage_documents: true,
            actor_id: "p1".to_owned(),
        }
    }

    fn course(state: &str) -> Course {
        Course {
            id: "c1".to_owned(),
            title: "Safety basics".to_owned(),
            description: "Work safely".to_owned(),
            provider: "Internal".to_owned(),
            duration_min: 60,
            required_for: String::new(),
            state: state.to_owned(),
            version: 2,
            created_by: "u2".to_owned(),
            can_read_documents: true,
            can_manage_documents: true,
        }
    }

    #[test]
    fn course_doc_target_follows_read_and_history_gates() {
        let shown = course("published");
        assert_eq!(
            course_doc_target(Some(&shown), None, true),
            Some(("c1".to_owned(), 2))
        );
        assert_eq!(course_doc_target(Some(&shown), None, false), None);
        assert_eq!(course_doc_target(None, None, true), None);
        let no_history = hist(CAP_COURSES, false);
        assert_eq!(
            course_doc_target(Some(&shown), Some(&no_history), true),
            None
        );
        let mut unreadable = shown.clone();
        unreadable.can_read_documents = false;
        assert_eq!(course_doc_target(Some(&unreadable), None, true), None);
    }

    #[test]
    fn scoped_view_hides_result_from_previous_scope() {
        let stale = ("scope-7".to_owned(), Ok(Some(course("published"))));
        assert!(matches!(scoped_view(Some(&stale), "scope-9"), View::Wait));
        let fresh = ("scope-9".to_owned(), Ok(Some(course("published"))));
        assert!(
            matches!(scoped_view(Some(&fresh), "scope-9"), View::Ready(Some(found)) if found.id == "c1")
        );
        let failed = ("scope-9".to_owned(), Err(LearnError::NotFound));
        assert!(matches!(
            scoped_view::<Option<Course>>(Some(&failed), "scope-9"),
            View::Fail(LearnError::NotFound)
        ));
        let stale_fail = ("scope-7".to_owned(), Err(LearnError::NotFound));
        assert!(matches!(
            scoped_view::<Option<Course>>(Some(&stale_fail), "scope-9"),
            View::Wait
        ));
        assert!(matches!(
            scoped_view::<Option<Course>>(None, "scope-9"),
            View::Wait
        ));
    }

    #[test]
    fn settle_scope_rejects_completion_from_previous_scope() {
        use std::future::Future;
        use std::task::{Context as TaskContext, Poll, Waker};
        fn poll_once<F: Future>(future: F) -> Poll<F::Output> {
            let mut future = Box::pin(future);
            let waker = Waker::noop();
            let mut cx = TaskContext::from_waker(&waker);
            future.as_mut().poll(&mut cx)
        }
        let fresh = settle_scope(
            || "scope-9".to_owned(),
            "scope-9".to_owned(),
            Ok::<Option<Course>, LearnError>(Some(course("published"))),
        );
        assert!(
            matches!(poll_once(fresh), Poll::Ready((tag, Ok(Some(found)))) if tag == "scope-9" && found.id == "c1")
        );
        let stale_data = settle_scope(
            || "scope-9".to_owned(),
            "scope-7".to_owned(),
            Ok::<Option<Course>, LearnError>(Some(course("published"))),
        );
        assert!(poll_once(stale_data).is_pending());
        let stale_error = settle_scope(
            || "scope-9".to_owned(),
            "scope-7".to_owned(),
            Err::<Option<Course>, LearnError>(LearnError::NotFound),
        );
        assert!(poll_once(stale_error).is_pending());
        let fresh_error = settle_scope(
            || "scope-9".to_owned(),
            "scope-9".to_owned(),
            Err::<Option<Course>, LearnError>(LearnError::NotFound),
        );
        assert!(matches!(
            poll_once(fresh_error),
            Poll::Ready((_, Err(LearnError::NotFound)))
        ));
    }

    #[test]
    fn port_scope_retains_binding_against_address_reuse() {
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let first: Arc<dyn LearnPort> = Arc::new(CountPort(Arc::clone(&count)));
        let alias = Arc::clone(&first);
        let stale = port_scope(&first);
        assert_eq!(stale, port_scope(&alias));
        drop(first);
        drop(alias);
        let second: Arc<dyn LearnPort> = Arc::new(CountPort(count));
        let fresh = port_scope(&second);
        assert_eq!(fresh, port_scope(&second));
        assert_ne!(stale, fresh);
        assert_eq!(
            learn_scope(&second, "acme", "c1"),
            learn_scope(&second, "acme", "c1")
        );
        assert_ne!(
            learn_scope(&second, "acme", "c1"),
            learn_scope(&second, "acme", "c2")
        );
        assert_ne!(
            learn_scope(&second, "acme", ""),
            learn_scope(&second, "northstar", "")
        );
    }

    fn access() -> WorkspaceAccess {
        WorkspaceAccess {
            can_write: true,
            can_review: true,
            actor_id: "u1".to_owned(),
            people: vec![Person {
                id: "p1".to_owned(),
                name: "Niran".to_owned(),
            }],
        }
    }

    #[test]
    fn purchased_actions_follow_assignment_and_result_settle() {
        let own = detail("assigned", "", true, false);
        assert_eq!(actions_for_purchased(&own, None), actions_for(&own));
        assert_eq!(
            actions_for_purchased(&own, Some(&granted())),
            vec![AssignmentAction::Start]
        );
        let denied = with_cap(CAP_ASSIGNMENTS, ctl(true, false));
        assert!(actions_for_purchased(&own, Some(&denied)).is_empty());
        let absent = without_cap(CAP_ASSIGNMENTS);
        assert!(actions_for_purchased(&own, Some(&absent)).is_empty());
    }

    #[test]
    fn purchased_complete_needs_results_and_certificates_when_required() {
        let required = detail("in_progress", "CERT-1", true, false);
        let no_results = with_cap(CAP_RESULTS, ctl(true, false));
        assert!(actions_for_purchased(&required, Some(&no_results)).is_empty());
        let no_certs = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(actions_for_purchased(&required, Some(&no_certs)).is_empty());
        assert_eq!(
            actions_for_purchased(&required, Some(&granted())),
            vec![AssignmentAction::Complete]
        );
        let optional = detail("in_progress", "", true, false);
        assert_eq!(
            actions_for_purchased(&optional, Some(&no_certs)),
            vec![AssignmentAction::Complete]
        );
    }

    #[test]
    fn purchased_waive_needs_result_settle_cancel_needs_assignment_settle() {
        let reviewer = detail("assigned", "", false, true);
        let no_results = with_cap(CAP_RESULTS, ctl(true, false));
        assert_eq!(
            actions_for_purchased(&reviewer, Some(&no_results)),
            vec![AssignmentAction::Cancel]
        );
        assert_eq!(
            actions_for_purchased(&reviewer, Some(&granted())),
            vec![AssignmentAction::Waive, AssignmentAction::Cancel]
        );
        let no_assignments = with_cap(CAP_ASSIGNMENTS, ctl(true, false));
        assert!(actions_for_purchased(&reviewer, Some(&no_assignments)).is_empty());
    }

    #[test]
    fn purchased_revoke_needs_certificate_settle() {
        let mut done = detail("completed", "", true, true);
        done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: String::new(),
        });
        assert!(can_revoke_purchased(&done, None));
        assert!(can_revoke_purchased(&done, Some(&granted())));
        let denied = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!can_revoke_purchased(&done, Some(&denied)));
        assert!(plan_revoke_purchased(&None, &done, Some(&denied), "Certificate issued in error").is_none());
        assert!(plan_revoke_purchased(&None, &done, Some(&granted()), "Certificate issued in error").is_some());
    }

    #[test]
    fn purchased_benefit_needs_certificate_history_and_settle() {
        let mut owned = detail("completed", "", true, false);
        owned.benefit_code = Some("BC1".to_owned());
        assert!(can_check_eligibility_purchased(&owned, None));
        assert!(can_check_eligibility_purchased(&owned, Some(&granted())));
        let no_history = hist(CAP_CERTIFICATES, false);
        assert!(!can_check_eligibility_purchased(
            &owned,
            Some(&no_history)
        ));
        assert!(plan_eligibility_purchased(
            &None,
            &owned,
            Some(&no_history),
            "2026-02-01"
        )
        .is_none());
        assert!(plan_eligibility_purchased(
            &None,
            &owned,
            Some(&granted()),
            "2026-02-01"
        )
        .is_some());
        let facts = EligibilityFacts {
            person_id: "p1".to_owned(),
            eligibility_code: "BC1".to_owned(),
            effective_date: "2026-02-01".to_owned(),
            eligible: true,
            certificates: Vec::new(),
        };
        assert!(can_consume_purchased(
            &owned,
            None,
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        assert!(can_consume_purchased(
            &owned,
            Some(&granted()),
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        let denied = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!can_consume_purchased(
            &owned,
            Some(&denied),
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        assert!(plan_consume_purchased(
            &None,
            &owned,
            Some(&denied),
            Some(&facts),
            "e1",
            "2026-02-01"
        )
        .is_none());
        assert!(plan_consume_purchased(
            &None,
            &owned,
            Some(&granted()),
            Some(&facts),
            "e1",
            "2026-02-01"
        )
        .is_some());
    }

    #[test]
    fn benefit_code_absent_cannot_check_or_consume_with_certificate() {
        let mut done = detail("completed", "", true, false);
        done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "BC1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: String::new(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: String::new(),
        });
        assert_eq!(benefit_code_of(&done), None);
        assert!(!can_check_eligibility(&done));
        assert!(!can_check_eligibility_purchased(&done, None));
        assert!(plan_eligibility(&None, &done, "2026-02-01").is_none());
        let facts = EligibilityFacts {
            person_id: "p1".to_owned(),
            eligibility_code: "BC1".to_owned(),
            effective_date: "2026-02-01".to_owned(),
            eligible: true,
            certificates: Vec::new(),
        };
        assert!(!can_consume(&done, Some(&facts), "2026-02-01", "e1"));
        assert!(!can_consume_purchased(
            &done,
            None,
            Some(&facts),
            "2026-02-01",
            "e1"
        ));
        assert!(plan_consume(&None, &done, Some(&facts), "e1", "2026-02-01").is_none());
        assert!(plan_consume_purchased(
            &None,
            &done,
            None,
            Some(&facts),
            "e1",
            "2026-02-01"
        )
        .is_none());
    }

    #[test]
    fn benefit_continuation_href_needs_handoff_code_and_valid_slug() {
        let mut ready = detail("completed", "", true, false);
        ready.handoff = Some(Handoff {
            id: "h1".to_owned(),
            status: "ready".to_owned(),
            eligibility_code: "ELIG-7".to_owned(),
            source_assignment_version: 2,
        });
        ready.benefit_code = Some("BENEFIT-9".to_owned());
        assert_eq!(
            benefit_continuation_href("acme", &ready),
            Some("/holdings/acme/people-organization/benefits/enrollments".to_owned())
        );
        assert_eq!(
            benefit_continuation_href(" acme ", &ready),
            Some("/holdings/acme/people-organization/benefits/enrollments".to_owned())
        );
        let mut no_code = ready.clone();
        no_code.benefit_code = None;
        assert_eq!(benefit_continuation_href("acme", &no_code), None);
        let mut blank_code = ready.clone();
        blank_code.benefit_code = Some("  ".to_owned());
        assert_eq!(benefit_continuation_href("acme", &blank_code), None);
        let mut no_handoff = ready.clone();
        no_handoff.handoff = None;
        assert_eq!(benefit_continuation_href("acme", &no_handoff), None);
        for slug in ["", "Acme", "a/b", "a b", "..", "acme!"] {
            assert_eq!(benefit_continuation_href(slug, &ready), None);
        }
        assert_eq!(
            benefit_continuation_href(&"a".repeat(129), &ready),
            None
        );
    }

    #[test]
    fn purchased_enroll_needs_all_three_new_work_flags() {
        let published = course("published");
        let access = access();
        assert!(can_enroll_purchased(&published, &access, None));
        assert!(can_enroll_purchased(&published, &access, Some(&granted())));
        let no_assignments = with_cap(CAP_ASSIGNMENTS, ctl(false, true));
        assert!(!can_enroll_purchased(&published, &access, Some(&no_assignments)));
        let no_courses = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!can_enroll_purchased(&published, &access, Some(&no_courses)));
        let no_ref = without_cap(CAP_LEARNER_REF);
        assert!(!can_enroll_purchased(&published, &access, Some(&no_ref)));
        assert!(plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&no_ref),
            "p1",
            "2026-02-01",
            "Required safety training"
        )
        .is_none());
        assert!(plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training"
        )
        .is_some());
    }

    #[test]
    fn assign_pick_selects_only_published_courses_and_plans_enroll() {
        let published = course("published");
        let items = vec![course("draft"), published.clone()];
        assert_eq!(published_courses(&items), vec![published.clone()]);
        assert_eq!(assign_course_of(&items, "c1"), Some(published.clone()));
        assert_eq!(assign_course_of(&items, " c1 "), Some(published.clone()));
        assert_eq!(assign_course_of(&items, ""), None);
        assert_eq!(assign_course_of(&items, "missing"), None);
        let mut retired = course("retired");
        retired.id = "c9".to_owned();
        assert_eq!(assign_course_of(&[retired], "c9"), None);
        let full_access = access();
        let picked = assign_course_of(&items, "c1").expect("published pick");
        let planned = plan_enroll_purchased(
            &None,
            &picked,
            &full_access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("reviewer assign plans");
        assert_eq!(planned.course_id, "c1");
        assert_eq!(planned.request.course_version, 2);
        let denied = without_cap(CAP_LEARNER_REF);
        assert!(plan_enroll_purchased(
            &None,
            &picked,
            &full_access,
            Some(&denied),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .is_none());
        let mut learner_only = access();
        learner_only.can_review = false;
        assert!(plan_enroll_purchased(
            &None,
            &picked,
            &learner_only,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .is_none());
    }

    #[test]
    fn purchased_course_gates_split_publish_from_settle() {
        let access = access();
        assert!(can_create_course_purchased(&access, None));
        let no_new = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!can_create_course_purchased(&access, Some(&no_new)));
        assert!(plan_create_course_purchased(
            &None,
            &access,
            Some(&no_new),
            "New course",
            "A new course description",
            "Internal",
            "60",
            ""
        )
        .is_none());
        let draft = course("draft");
        assert_eq!(
            course_actions_for_purchased(&draft, &access, Some(&no_new)),
            vec![CourseAction::Reject]
        );
        assert_eq!(
            course_actions_for_purchased(&draft, &access, Some(&granted())),
            vec![CourseAction::Publish, CourseAction::Reject]
        );
        let published = course("published");
        let no_settle = with_cap(CAP_COURSES, ctl(true, false));
        assert!(course_actions_for_purchased(&published, &access, Some(&no_settle)).is_empty());
        assert_eq!(
            course_actions_for_purchased(&published, &access, Some(&granted())),
            vec![CourseAction::Retire]
        );
        assert!(plan_course_change_purchased(
            &None,
            &published,
            &access,
            Some(&no_settle),
            CourseAction::Retire,
            "Course superseded by a newer version"
        )
        .is_none());
    }

    #[test]
    fn purchased_plan_draft_rejects_package_denied_action() {
        let own = detail("assigned", "", true, false);
        let denied = with_cap(CAP_ASSIGNMENTS, ctl(true, false));
        assert!(plan_draft_purchased(
            &None,
            &own,
            Some(&denied),
            AssignmentAction::Start,
            "",
            "",
            "",
            "Started the safety course",
            "",
            "",
            ""
        )
        .is_none());
        assert!(plan_draft_purchased(
            &None,
            &own,
            Some(&granted()),
            AssignmentAction::Start,
            "",
            "",
            "",
            "Started the safety course",
            "",
            "",
            ""
        )
        .is_some());
        assert_eq!(
            effective_pick_purchased(&own, Some(&denied), AssignmentAction::Start),
            AssignmentAction::Start
        );
    }

    #[test]
    fn held_resume_requires_current_permission_version_and_facts() {
        let err = LearnError::Unavailable("down".to_owned());
        let in_progress = detail("in_progress", "", true, false);
        let held_change = plan_draft_purchased(
            &None,
            &in_progress,
            Some(&granted()),
            AssignmentAction::Complete,
            "attended",
            "90",
            "Evidence of completion",
            "Completed the course",
            "",
            "",
            "",
        )
        .expect("complete plans");
        assert!(change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&in_progress),
            Some(&granted())
        ));
        let mut revoked = in_progress.clone();
        revoked.can_write = false;
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&revoked),
            Some(&granted())
        ));
        let no_results = with_cap(CAP_RESULTS, ctl(true, false));
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&in_progress),
            Some(&no_results)
        ));
        let mut bumped = in_progress.clone();
        bumped.version = 3;
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            Some(&bumped),
            Some(&granted())
        ));
        assert!(change_stale(
            &Some(held_change.clone()),
            Some(&err),
            Some(&bumped),
            Some(&granted())
        ));
        assert!(!change_stale(
            &Some(held_change.clone()),
            Some(&err),
            Some(&in_progress),
            Some(&granted())
        ));
        assert!(!change_resumable(
            &Some(held_change.clone()),
            Some(&err),
            None,
            Some(&granted())
        ));
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!change_stale(
            &Some(held_change.clone()),
            Some(&conflict),
            Some(&bumped),
            Some(&granted())
        ));
        assert!(!change_resumable(
            &Some(held_change),
            Some(&conflict),
            Some(&in_progress),
            Some(&granted())
        ));
        let mut done = detail("completed", "", true, true);
        done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: String::new(),
        });
        let held_revoke = plan_revoke_purchased(
            &None,
            &done,
            Some(&granted()),
            "Certificate issued in error",
        )
        .expect("revoke plans");
        assert!(revoke_resumable(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&done),
            Some(&granted())
        ));
        let mut no_review = done.clone();
        no_review.can_review = false;
        assert!(!revoke_resumable(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&no_review),
            Some(&granted())
        ));
        let mut stale_version = done.clone();
        if let Some(cert) = stale_version.certificate.as_mut() {
            cert.source_assignment_version = 1;
        }
        assert!(can_revoke_purchased(&stale_version, Some(&granted())));
        assert!(!revoke_resumable(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&stale_version),
            Some(&granted())
        ));
        assert!(revoke_stale(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&stale_version),
            Some(&granted())
        ));
        assert!(!revoke_stale(
            &Some(held_revoke.clone()),
            Some(&err),
            Some(&done),
            Some(&granted())
        ));
        let no_certs = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!revoke_resumable(
            &Some(held_revoke),
            Some(&err),
            Some(&done),
            Some(&no_certs)
        ));
        let mut owned = detail("completed", "", true, false);
        owned.benefit_code = Some("BC1".to_owned());
        let facts = EligibilityFacts {
            person_id: "p1".to_owned(),
            eligibility_code: "BC1".to_owned(),
            effective_date: "2026-02-01".to_owned(),
            eligible: true,
            certificates: Vec::new(),
        };
        let held_consume = plan_consume_purchased(
            &None,
            &owned,
            Some(&granted()),
            Some(&facts),
            "e1",
            "2026-02-01",
        )
        .expect("consume plans");
        assert!(consume_resumable(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&owned),
            Some(&granted()),
            Some(&facts)
        ));
        let mut no_write = owned.clone();
        no_write.can_write = false;
        assert!(!consume_resumable(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&no_write),
            Some(&granted()),
            Some(&facts)
        ));
        assert!(consume_stale(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&no_write),
            Some(&granted()),
            Some(&facts)
        ));
        assert!(!consume_stale(
            &Some(held_consume.clone()),
            Some(&err),
            Some(&owned),
            Some(&granted()),
            Some(&facts)
        ));
        assert!(!consume_resumable(
            &Some(held_consume),
            Some(&err),
            Some(&owned),
            Some(&granted()),
            None
        ));
    }

    fn hist(cap: &str, history: bool) -> PurchaseControls {
        let mut map = granted();
        map.insert(
            cap.to_owned(),
            PurchaseControl {
                new_work: true,
                settle_existing: true,
                history,
                revision: "rev-1".to_owned(),
            },
        );
        map
    }

    #[test]
    fn purchased_metric_history_gates() {
        let completions = ExecutiveMetricKind::Completions;
        let overdue = ExecutiveMetricKind::OverdueRequired;
        assert!(metric_allowed(completions, None));
        assert!(metric_allowed(overdue, None));
        assert!(metric_allowed(completions, Some(&granted())));
        assert!(metric_allowed(overdue, Some(&granted())));
        let no_assignments = hist(CAP_ASSIGNMENTS, false);
        assert!(!metric_allowed(completions, Some(&no_assignments)));
        assert!(!metric_allowed(overdue, Some(&no_assignments)));
        let no_results = hist(CAP_RESULTS, false);
        assert!(!metric_allowed(completions, Some(&no_results)));
        assert!(metric_allowed(overdue, Some(&no_results)));
        let absent = without_cap(CAP_RESULTS);
        assert!(!metric_allowed(completions, Some(&absent)));
        assert!(metric_allowed(overdue, Some(&absent)));
        assert!(plan_metric_purchased(
            &None,
            Some(&no_results),
            completions,
            MetricBreakdown::Month,
            "2026-01-01",
            "2026-04-01"
        )
        .is_none());
        assert!(plan_metric_purchased(
            &None,
            Some(&no_results),
            overdue,
            MetricBreakdown::Default,
            "",
            ""
        )
        .is_some());
        assert!(plan_metric_purchased(
            &None,
            Some(&granted()),
            completions,
            MetricBreakdown::Month,
            "2026-04-01",
            "2026-01-01"
        )
        .is_none());
    }

    #[test]
    fn purchased_document_history_gates() {
        let course = course("published");
        assert!(can_read_course_documents_purchased(&course, None));
        assert!(can_read_course_documents_purchased(
            &course,
            Some(&granted())
        ));
        let no_courses = hist(CAP_COURSES, false);
        assert!(!can_read_course_documents_purchased(
            &course,
            Some(&no_courses)
        ));
        let absent = without_cap(CAP_COURSES);
        assert!(!can_read_course_documents_purchased(
            &course,
            Some(&absent)
        ));
        let done = detail("completed", "", true, false);
        assert!(can_read_certificate_documents_purchased(&done, None));
        assert!(can_read_certificate_documents_purchased(
            &done,
            Some(&granted())
        ));
        let no_certs = hist(CAP_CERTIFICATES, false);
        assert!(!can_read_certificate_documents_purchased(
            &done,
            Some(&no_certs)
        ));
        let mut not_own = detail("completed", "", false, false);
        not_own.can_read_documents = false;
        assert!(!can_read_certificate_documents_purchased(
            &not_own,
            Some(&granted())
        ));
        let mut no_course_read = course.clone();
        no_course_read.can_read_documents = false;
        assert!(!can_read_course_documents_purchased(
            &no_course_read,
            Some(&granted())
        ));
    }

    #[test]
    fn assignment_queue_query_of_trims_and_maps() {
        let plain = assignment_queue_query_of("  safety  ", None, None, true);
        assert_eq!(plain.search.as_deref(), Some("safety"));
        assert_eq!(plain.status, None);
        assert!(plain.personal);
        assert_eq!(plain.limit, ASSIGNMENT_QUEUE_DEFAULT_LIMIT);
        assert_eq!(plain.cursor, None);
        let empty = assignment_queue_query_of(
            "   ",
            Some("assigned".into()),
            Some(AssignmentQueueCursor {
                updated_at: 7,
                id: "a1".into(),
            }),
            false,
        );
        assert_eq!(empty.search, None);
        assert_eq!(empty.status.as_deref(), Some("assigned"));
        assert!(!empty.personal);
        assert_eq!(
            empty.cursor,
            Some(AssignmentQueueCursor {
                updated_at: 7,
                id: "a1".into(),
            })
        );
    }

    #[test]
    fn assignment_queue_merge_appends_page_and_refreshes_seen() {
        let item = |id: &str| Assignment {
            id: id.to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-15".to_owned(),
            state: "assigned".to_owned(),
            score_bps: None,
        };
        let mut done = item("a2");
        done.state = "completed".to_owned();
        done.score_bps = Some(9000);
        let merged = assignment_queue_merge(&[item("a1"), item("a2")], &[done, item("a3")]);
        assert_eq!(
            merged.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["a1", "a2", "a3"]
        );
        assert_eq!(merged[1].state, "completed");
        assert_eq!(merged[1].score_bps, Some(9000));
        assert_eq!(assignment_queue_merge(&[], &[item("a1")]).len(), 1);
        assert!(assignment_queue_merge(&[item("a1")], &[]).len() == 1);
    }

    #[test]
    fn progress_of_saturates_score_sum() {
        let item = |score_bps: i64| Assignment {
            id: "a1".to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety basics".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-15".to_owned(),
            state: "completed".to_owned(),
            score_bps: Some(score_bps),
        };
        let progress = progress_of(&[item(i64::MAX), item(i64::MAX)]);
        assert_eq!(progress.avg_bps, Some(i64::MAX / 2));
        assert_eq!(progress.completed, 2);
    }

    #[test]
    fn purchases_state_fails_closed_until_ready() {
        let waiting: Option<Result<Option<PurchaseControls>, LearnError>> = None;
        assert_eq!(
            purchases_state(view(waiting.as_ref())),
            (Some(PurchaseControls::new()), false)
        );
        let failed = Some(Err(LearnError::Unauthorized));
        assert_eq!(
            purchases_state(view(failed.as_ref())),
            (Some(PurchaseControls::new()), false)
        );
        let absent = Some(Ok(None));
        assert_eq!(purchases_state(view(absent.as_ref())), (None, true));
        let ready = Some(Ok(Some(granted())));
        assert_eq!(
            purchases_state(view(ready.as_ref())),
            (Some(granted()), true)
        );
    }

    #[test]
    fn metric_breakdown_matrix_matches_server_kinds() {
        assert_eq!(
            metric_breakdowns_for(ExecutiveMetricKind::Completions),
            vec![
                MetricBreakdown::Default,
                MetricBreakdown::Month,
                MetricBreakdown::Branch,
                MetricBreakdown::Department,
            ]
        );
        assert_eq!(
            metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired),
            vec![
                MetricBreakdown::Default,
                MetricBreakdown::Status,
                MetricBreakdown::Branch,
                MetricBreakdown::Department,
            ]
        );
        assert!(!metric_breakdowns_for(ExecutiveMetricKind::Completions)
            .contains(&MetricBreakdown::Status));
        assert!(!metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired)
            .contains(&MetricBreakdown::Month));
    }

    #[test]
    fn effective_breakdown_keeps_valid_pick_and_clamps_stale_pick() {
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::Completions, MetricBreakdown::Branch),
            MetricBreakdown::Branch
        );
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Status),
            MetricBreakdown::Status
        );
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::Completions, MetricBreakdown::Status),
            MetricBreakdown::Default
        );
        assert_eq!(
            effective_breakdown(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Month),
            MetricBreakdown::Default
        );
    }

    #[test]
    fn every_advertised_breakdown_plans_a_server_query() {
        for breakdown in metric_breakdowns_for(ExecutiveMetricKind::Completions) {
            let planned = plan_metric(
                &None,
                ExecutiveMetricKind::Completions,
                breakdown,
                "2026-01-01",
                "2026-04-01",
            )
            .expect("completions breakdown must plan with a range");
            assert_eq!(planned.breakdown, breakdown);
            assert!(planned.from_ms.is_some() && planned.to_ms.is_some());
        }
        for breakdown in metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired) {
            let planned = plan_metric(
                &None,
                ExecutiveMetricKind::OverdueRequired,
                breakdown,
                "",
                "",
            )
            .expect("overdue breakdown must plan without a range");
            assert_eq!(planned.breakdown, breakdown);
            assert!(planned.from_ms.is_none() && planned.to_ms.is_none());
        }
        assert!(plan_metric(
            &None,
            ExecutiveMetricKind::Completions,
            MetricBreakdown::Status,
            "2026-01-01",
            "2026-04-01",
        )
        .is_none());
        assert!(plan_metric(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            MetricBreakdown::Month,
            "",
            "",
        )
        .is_none());
    }

    #[test]
    fn metric_titles_and_labels_cover_the_matrix() {
        assert_eq!(breakdown_label(MetricBreakdown::Default), "Overall");
        assert_eq!(breakdown_label(MetricBreakdown::Month), "Month");
        assert_eq!(breakdown_label(MetricBreakdown::Branch), "Branch");
        assert_eq!(breakdown_label(MetricBreakdown::Department), "Department");
        assert_eq!(breakdown_label(MetricBreakdown::Status), "Status");
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Default),
            "Completions"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Month),
            "Completions by month"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Branch),
            "Completions by branch"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::Completions, MetricBreakdown::Department),
            "Completions by department"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Default),
            "Overdue required learning"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Status),
            "Overdue required learning by status"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Branch),
            "Overdue required learning by branch"
        );
        assert_eq!(
            metric_title(ExecutiveMetricKind::OverdueRequired, MetricBreakdown::Department),
            "Overdue required learning by department"
        );
    }

    fn overdue_row() -> EvidenceRow {
        EvidenceRow {
            id: "a1".to_owned(),
            assignment_id: None,
            event_version: None,
            version: Some(3),
            status: "assigned".to_owned(),
            created_at: None,
            due_date: Some("2026-11-25".to_owned()),
            updated_at: Some(1700000000000),
            course_title: "Safety".to_owned(),
            required_for: Some("Staff".to_owned()),
        }
    }

    fn completion_evidence_row() -> EvidenceRow {
        EvidenceRow {
            id: "event-1".to_owned(),
            assignment_id: Some("a1".to_owned()),
            event_version: Some(2),
            version: None,
            status: "completed".to_owned(),
            created_at: Some(1700000000000),
            due_date: None,
            updated_at: None,
            course_title: "Safety".to_owned(),
            required_for: None,
        }
    }

    #[test]
    fn evidence_gate_matches_metric_gate() {
        let all = granted();
        assert!(can_read_evidence(ExecutiveMetricKind::Completions, Some(&all)));
        assert!(can_read_evidence(
            ExecutiveMetricKind::OverdueRequired,
            Some(&all)
        ));
        let no_results = without_cap(CAP_RESULTS);
        assert!(!can_read_evidence(
            ExecutiveMetricKind::Completions,
            Some(&no_results)
        ));
        assert!(can_read_evidence(
            ExecutiveMetricKind::OverdueRequired,
            Some(&no_results)
        ));
        let no_assignments = without_cap(CAP_ASSIGNMENTS);
        assert!(!can_read_evidence(
            ExecutiveMetricKind::Completions,
            Some(&no_assignments)
        ));
        assert!(!can_read_evidence(
            ExecutiveMetricKind::OverdueRequired,
            Some(&no_assignments)
        ));
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            Some(&no_assignments),
            "",
            "",
            "",
            None,
        )
        .is_none());
        assert!(plan_evidence_detail(
            ExecutiveMetricKind::Completions,
            Some(&no_results),
            "event-1",
            "2026-01-01",
            "2026-04-01",
        )
        .is_none());
    }

    #[test]
    fn plan_evidence_search_ranges_and_bounds() {
        let all = granted();
        let completions = plan_evidence_search(
            &None,
            ExecutiveMetricKind::Completions,
            Some(&all),
            " saf ",
            "2026-01-01",
            "2026-04-01",
            None,
        )
        .expect("completions search plans");
        assert_eq!(completions.query, "saf");
        assert_eq!(completions.limit, EVIDENCE_LIMIT);
        assert!(completions.from_ms.is_some() && completions.to_ms.is_some());
        assert!(completions.from_ms < completions.to_ms);
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::Completions,
            Some(&all),
            "",
            "2026-04-01",
            "2026-01-01",
            None,
        )
        .is_none());
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::Completions,
            Some(&all),
            "",
            "",
            "",
            None,
        )
        .is_none());
        let overdue = plan_evidence_search(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            "",
            "2026-01-01",
            "2026-04-01",
            None,
        )
        .expect("overdue search plans without a range");
        assert!(overdue.from_ms.is_none() && overdue.to_ms.is_none());
        assert!(plan_evidence_search(
            &None,
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            &"x".repeat(101),
            "",
            "",
            None,
        )
        .is_none());
    }

    #[test]
    fn plan_evidence_detail_bounds() {
        let all = granted();
        let detail = plan_evidence_detail(
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            " assignment-1 ",
            "",
            "",
        )
        .expect("overdue detail plans");
        assert_eq!(detail.id, "assignment-1");
        assert!(detail.from_ms.is_none() && detail.to_ms.is_none());
        assert!(plan_evidence_detail(
            ExecutiveMetricKind::OverdueRequired,
            Some(&all),
            "  ",
            "",
            "",
        )
        .is_none());
        assert!(plan_evidence_detail(
            ExecutiveMetricKind::Completions,
            Some(&all),
            "event-1",
            "",
            "",
        )
        .is_none());
    }

    #[test]
    fn evidence_cursors_follow_kind_shape() {
        let completion = evidence_cursor_for(
            ExecutiveMetricKind::Completions,
            &completion_evidence_row(),
        )
        .expect("completion cursor");
        assert_eq!(completion.created_at, Some(1700000000000));
        assert_eq!(completion.due_date, None);
        assert_eq!(completion.id, "event-1");
        assert!(evidence_cursor_for(
            ExecutiveMetricKind::OverdueRequired,
            &completion_evidence_row(),
        )
        .is_none());
        let overdue = evidence_cursor_for(
            ExecutiveMetricKind::OverdueRequired,
            &overdue_row(),
        )
        .expect("overdue cursor");
        assert_eq!(overdue.created_at, None);
        assert_eq!(overdue.due_date.as_deref(), Some("2026-11-25"));
        assert!(evidence_cursor_for(
            ExecutiveMetricKind::Completions,
            &overdue_row(),
        )
        .is_none());
        let rows = vec![overdue_row()];
        assert_eq!(
            next_evidence_cursor(ExecutiveMetricKind::OverdueRequired, &rows),
            Some(overdue.clone())
        );
        assert_eq!(
            next_evidence_cursor(ExecutiveMetricKind::OverdueRequired, &[]),
            None
        );
        let mut bad_due = overdue_row();
        bad_due.due_date = Some("not-a-date".to_owned());
        assert!(evidence_cursor_for(ExecutiveMetricKind::OverdueRequired, &bad_due).is_none());
    }

    #[test]
    fn evidence_probe_row_is_not_shown_and_next_cursor_uses_page_end() {
        let rows: Vec<EvidenceRow> = (0..=EVIDENCE_LIMIT)
            .map(|index| {
                let mut row = overdue_row();
                row.id = format!("a{index}");
                row
            })
            .collect();
        assert!(evidence_has_more(&rows));
        let page = evidence_page_rows(&rows);
        assert_eq!(page.len(), EVIDENCE_LIMIT as usize);
        assert_eq!(page.last().expect("page end").id, "a24");
        let cursor = next_evidence_cursor(ExecutiveMetricKind::OverdueRequired, &page)
            .expect("page-end cursor");
        assert_eq!(cursor.id, "a24");
        assert_eq!(cursor.due_date.as_deref(), Some("2026-11-25"));
        let exact = &rows[..EVIDENCE_LIMIT as usize];
        assert!(!evidence_has_more(exact));
        assert_eq!(evidence_page_rows(exact), exact);
        assert_eq!(evidence_page_rows(&rows[..2]), rows[..2]);
        assert!(!evidence_has_more(&rows[..2]));
    }

    #[test]
    fn evidence_lines_render_real_row_fields() {
        assert_eq!(
            evidence_lines(&[overdue_row()]),
            vec!["Safety · Assigned · Due 2026-11-25 · Staff".to_owned()]
        );
        assert_eq!(
            evidence_lines(&[completion_evidence_row()]),
            vec!["Safety · Completed".to_owned()]
        );
        assert!(evidence_lines(&[]).is_empty());
    }

    fn document_file() -> UploadFile {
        UploadFile::new(
            "material.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"bytes".to_vec(),
        )
        .expect("valid document file")
    }

    fn document_page(state: &str, source: &str, link_state: &str) -> DocumentPage {
        DocumentPage {
            items: vec![crate::port::DocumentSet {
                id: "set-1".to_owned(),
                state: state.to_owned(),
                required_count: 0,
                expected_target_version: 2,
                links: vec![DocumentLink {
                    id: "link-1".to_owned(),
                    filename: "material.pdf".to_owned(),
                    media_type: "application/pdf".to_owned(),
                    bytes: Some(12),
                    source_state: Some(source.to_owned()),
                    link_state: link_state.to_owned(),
                    preview_available: false,
                    created_at: 10,
                    expires_at: 99,
                }],
            }],
        }
    }

    #[test]
    fn document_open_gates_match_file_states() {
        fn link(id: &str, source: Option<&str>, state: &str, preview: bool) -> DocumentLink {
            DocumentLink {
                id: id.to_owned(),
                filename: "material.pdf".to_owned(),
                media_type: "application/pdf".to_owned(),
                bytes: Some(12),
                source_state: source.map(str::to_owned),
                link_state: state.to_owned(),
                preview_available: preview,
                created_at: 10,
                expires_at: 99,
            }
        }
        let ready = link("link-1", Some("available"), "bound", true);
        assert!(document_preview_ok(&ready));
        assert!(document_download_ok(&ready));
        let scanning = link("link-1", Some("quarantined"), "bound", true);
        assert!(document_preview_ok(&scanning));
        assert!(!document_download_ok(&scanning));
        let no_preview = link("link-1", Some("available"), "bound", false);
        assert!(!document_preview_ok(&no_preview));
        assert!(document_download_ok(&no_preview));
        let draft = link("link-1", Some("available"), "draft", true);
        assert!(document_preview_ok(&draft));
        assert!(document_download_ok(&draft));
        for state in ["withdrawn", "expired"] {
            let gone = link("link-1", Some("available"), state, true);
            assert!(!document_active(&gone));
            assert!(!document_preview_ok(&gone));
            assert!(!document_download_ok(&gone));
        }
        let no_source = link("link-1", None, "bound", true);
        assert!(document_preview_ok(&no_source));
        assert!(!document_download_ok(&no_source));
        let blank = link("  ", Some("available"), "bound", true);
        assert!(!document_preview_ok(&blank));
        assert!(!document_download_ok(&blank));
    }

    #[test]
    fn document_manage_gates_match_roles_and_purchases() {
        let published = course("published");
        assert!(can_manage_course_documents(
            &published,
            Some(&access()),
            Some(&granted())
        ));
        assert!(can_manage_course_documents(&published, Some(&access()), None));
        assert!(!can_manage_course_documents(
            &published,
            None,
            Some(&granted())
        ));
        let no_new = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!can_manage_course_documents(
            &published,
            Some(&access()),
            Some(&no_new)
        ));
        let mut reviewer_course = course("published");
        reviewer_course.can_manage_documents = false;
        assert!(!can_manage_course_documents(
            &reviewer_course,
            Some(&access()),
            Some(&granted())
        ));
        let mut manager_access = access();
        manager_access.can_write = false;
        manager_access.can_review = false;
        assert!(can_manage_course_documents(
            &published,
            Some(&manager_access),
            Some(&granted())
        ));
        let own_done = detail("completed", "", true, false);
        assert!(can_manage_certificate_documents(&own_done, Some(&granted())));
        let manager_done = detail("completed", "", false, true);
        assert!(can_manage_certificate_documents(
            &manager_done,
            Some(&granted())
        ));
        let mut other_done = detail("completed", "", false, false);
        other_done.can_manage_documents = false;
        assert!(!can_manage_certificate_documents(
            &other_done,
            Some(&granted())
        ));
        let own_active = detail("in_progress", "", true, false);
        assert!(can_manage_certificate_documents(
            &own_active,
            Some(&granted())
        ));
        let no_settle = with_cap(CAP_CERTIFICATES, ctl(true, false));
        assert!(!can_manage_certificate_documents(
            &own_done,
            Some(&no_settle)
        ));
        let mut revoked_done = detail("completed", "", false, true);
        revoked_done.certificate = Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-1".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "evidence-1".to_owned(),
            source_assignment_version: 2,
            revocation_id: "rev-1".to_owned(),
        });
        assert!(!can_manage_certificate_documents(
            &revoked_done,
            Some(&granted())
        ));
        let mut active_done = revoked_done.clone();
        active_done
            .certificate
            .as_mut()
            .expect("active certificate")
            .revocation_id = String::new();
        assert!(can_manage_certificate_documents(
            &active_done,
            Some(&granted())
        ));
    }

    #[test]
    fn can_bind_document_set_requires_draft_ready_links() {
        assert_eq!(
            can_bind_document_set(&document_page("draft", "available", "draft")),
            Some("set-1".to_owned())
        );
        assert_eq!(
            can_bind_document_set(&document_page("draft", "quarantined", "draft")),
            None
        );
        assert_eq!(
            can_bind_document_set(&document_page("bound", "available", "bound")),
            None
        );
        assert_eq!(can_bind_document_set(&DocumentPage { items: vec![] }), None);
    }

    #[test]
    fn plan_document_add_and_bind_reuse_keys_for_same_input() {
        let file = document_file();
        let planned =
            plan_document_add(&None, "c1", 2, &file).expect("valid document add");
        let replayed =
            plan_document_add(&Some(planned.clone()), "c1", 2, &file).expect("replayed add");
        assert_eq!(replayed.key, planned.key);
        let other = UploadFile::new(
            "other.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"bytes".to_vec(),
        )
        .expect("valid other file");
        let replanned =
            plan_document_add(&Some(planned.clone()), "c1", 2, &other).expect("new add");
        assert_ne!(replanned.key, planned.key);
        let fresh =
            plan_document_add(&None, "c1", 2, &file).expect("fresh add");
        assert_ne!(fresh.key, planned.key);
        let same_size = UploadFile::new(
            "material.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"byteX".to_vec(),
        )
        .expect("valid same-size file");
        let replaced =
            plan_document_add(&Some(planned.clone()), "c1", 2, &same_size).expect("replaced add");
        assert_ne!(replaced.key, planned.key);
        assert!(plan_document_add(&None, "c1", 0, &file).is_none());
        let bad = UploadFile {
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            bytes: Arc::new(vec![1]),
        };
        assert!(plan_document_add(&None, "c1", 2, &bad).is_none());
        let ready = document_page("draft", "available", "draft");
        let bind = plan_document_bind(&None, &ready, "c1", 2).expect("valid bind");
        assert_eq!(bind.set_id, "set-1");
        let bind_replay =
            plan_document_bind(&Some(bind.clone()), &ready, "c1", 2).expect("replayed bind");
        assert_eq!(bind_replay.key, bind.key);
        let bind_fresh = plan_document_bind(&None, &ready, "c1", 2).expect("fresh bind");
        assert_ne!(bind_fresh.key, bind.key);
        let bind_replanned =
            plan_document_bind(&Some(bind.clone()), &ready, "c1", 3).expect("replanned bind");
        assert_ne!(bind_replanned.key, bind.key);
        let bind_replayed =
            plan_document_bind(&Some(bind_replanned.clone()), &ready, "c1", 3)
                .expect("replayed replanned bind");
        assert_eq!(bind_replayed.key, bind_replanned.key);
        assert!(plan_document_bind(&None, &ready, "c1", 0).is_none());
        let waiting = document_page("draft", "quarantined", "draft");
        assert!(plan_document_bind(&None, &waiting, "c1", 2).is_none());
    }

    #[test]
    fn doc_resume_requires_current_target_version_key_and_retryable_error() {
        let file = document_file();
        let planned =
            plan_document_add(&None, "a1", 2, &file).expect("valid document add");
        let down = LearnError::Unavailable("down".to_owned());
        assert!(doc_add_resumable(&Some(planned.clone()), "a1", 2, Some(&down)));
        assert!(!doc_add_resumable(&Some(planned.clone()), "a2", 2, Some(&down)));
        assert!(!doc_add_resumable(&Some(planned.clone()), "a1", 3, Some(&down)));
        assert!(!doc_add_resumable(&Some(planned.clone()), "a1", 2, None));
        assert!(!doc_add_stale(&Some(planned.clone()), "a1", 2, Some(&down)));
        assert!(doc_add_stale(&Some(planned.clone()), "a2", 2, Some(&down)));
        assert!(!doc_add_stale(&Some(planned.clone()), "a2", 2, None));
        assert!(!doc_add_resumable(
            &Some(planned.clone()),
            "a1",
            2,
            Some(&LearnError::Conflict("stale".to_owned()))
        ));
        assert!(!doc_add_resumable(&None, "a1", 2, Some(&down)));
        let mut no_key = planned.clone();
        no_key.key = String::new();
        assert!(!doc_add_resumable(&Some(no_key.clone()), "a1", 2, Some(&down)));
        let replanned = plan_document_add(&Some(no_key), "a1", 2, &file)
            .expect("empty held key is not reused");
        assert!(!replanned.key.is_empty());
        assert_ne!(replanned.key, planned.key);
        let ready = document_page("draft", "available", "draft");
        let bind = plan_document_bind(&None, &ready, "a1", 2).expect("valid bind");
        assert!(doc_bind_resumable(
            &Some(bind.clone()),
            "set-1",
            "a1",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_resumable(
            &Some(bind.clone()),
            "set-2",
            "a1",
            2,
            Some(&down)
        ));
        assert!(doc_bind_stale(
            &Some(bind.clone()),
            "set-2",
            "a1",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_stale(
            &Some(bind.clone()),
            "set-1",
            "a1",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_stale(
            &Some(bind.clone()),
            "set-2",
            "a1",
            2,
            Some(&LearnError::Conflict("stale".to_owned()))
        ));
        assert!(!doc_bind_resumable(
            &Some(bind.clone()),
            "set-1",
            "a2",
            2,
            Some(&down)
        ));
        assert!(!doc_bind_resumable(
            &Some(bind),
            "set-1",
            "a1",
            3,
            Some(&down)
        ));
    }

    #[test]
    fn course_search_matches_title_case_insensitively() {
        let mut draft = course("draft");
        draft.title = "Privacy basics".to_owned();
        let items = vec![course("published"), draft];
        assert_eq!(filter_courses(&items, "").len(), 2);
        assert_eq!(filter_courses(&items, "  ").len(), 2);
        let hits = filter_courses(&items, "SAFETY");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Safety basics");
        assert_eq!(filter_courses(&items, "privacy").len(), 1);
        assert!(filter_courses(&items, "missing").is_empty());
    }

    #[test]
    fn course_search_ignores_provider_and_state() {
        let items = vec![course("published")];
        assert!(filter_courses(&items, "Internal").is_empty());
        assert!(filter_courses(&items, "published").is_empty());
        assert!(course_matches(&items[0], "safety bas"));
    }

    #[test]
    fn assignment_search_matches_title_or_learner_case_insensitively() {
        let mut mali = detail("assigned", "", false, false).assignment;
        mali.course_title = "Privacy".to_owned();
        mali.learner_name = "Mali".to_owned();
        let items = vec![detail("in_progress", "", true, false).assignment, mali];
        assert_eq!(search_assignments(&items, "").len(), 2);
        assert_eq!(search_assignments(&items, "safety").len(), 1);
        assert_eq!(search_assignments(&items, "MALI").len(), 1);
        assert_eq!(search_assignments(&items, "niran").len(), 1);
        assert!(search_assignments(&items, "nobody").is_empty());
        assert!(assignment_matches(&items[0], "  SAFETY  "));
    }

    #[test]
    fn assignment_search_combines_with_state_filter() {
        let items = vec![
            detail("assigned", "", true, false).assignment,
            detail("completed", "", true, false).assignment,
        ];
        let assigned = filter_assignments(&items, Some("assigned"));
        assert_eq!(assigned.len(), 1);
        assert_eq!(search_assignments(&assigned, "safety").len(), 1);
        assert!(search_assignments(&assigned, "privacy").is_empty());
        assert_eq!(
            search_assignments(&filter_assignments(&items, None), " ").len(),
            2
        );
    }

    use dioxus::prelude::{Element, Props, VirtualDom};

    struct CountPort(Arc<std::sync::atomic::AtomicUsize>);

    impl CountPort {
        fn tick(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl LearnPort for CountPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            self.tick();
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            self.tick();
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            self.tick();
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            self.tick();
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            self.tick();
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false))) })
        }

        fn get_worker_startup<'a>(
            &'a self,
            _selection: &'a WorkerSelection,
        ) -> crate::port::Fut<'a, WorkerView> {
            self.tick();
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "Learning worker setup is not available in this workspace.".into(),
                ))
            })
        }
    }

    #[derive(Clone)]
    struct Wrap(Arc<dyn LearnPort>);

    impl PartialEq for Wrap {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SectionProps {
        port: Wrap,
        holding_slug: String,
        id: String,
        section: Option<String>,
    }

    fn course_section_root(props: SectionProps) -> Element {
        CourseRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn assignment_section_root(props: SectionProps) -> Element {
        AssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn pane_root(props: SectionProps) -> Element {
        LearnerRecordPane(props.port.0, props.holding_slug, props.id)
    }

    fn learner_settings_root(props: SectionProps) -> Element {
        LearnerSettings(props.port.0, props.holding_slug, None)
    }

    fn course_pane_root(props: SectionProps) -> Element {
        CourseRecordPane(props.port.0, props.holding_slug, props.id)
    }

    fn course_pane_section_root(props: SectionProps) -> Element {
        CourseRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn assignment_pane_root(props: SectionProps) -> Element {
        AssignmentRecordPane(props.port.0, props.holding_slug, props.id)
    }

    fn assignment_pane_section_root(props: SectionProps) -> Element {
        AssignmentRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn learner_pane_section_root(props: SectionProps) -> Element {
        LearnerRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn learn_index_root(props: SectionProps) -> Element {
        LearnIndex(props.port.0, props.holding_slug)
    }

    fn learn_home_root(props: SectionProps) -> Element {
        LearnHome(props.port.0, props.holding_slug)
    }

    fn mine_root(props: SectionProps) -> Element {
        MineList(props.port.0, props.holding_slug, None, None)
    }

    fn assignment_list_root(props: SectionProps) -> Element {
        AssignmentList(props.port.0, props.holding_slug)
    }

    struct IndexDenyPort;

    impl LearnPort for IndexDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct IndexAccessDenyPort;

    impl LearnPort for IndexAccessDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct IndexBothDenyPort;

    impl LearnPort for IndexBothDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct IndexPackagePort;

    impl LearnPort for IndexPackagePort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::PackageRequired) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct IndexPurchasesFailPort;

    impl LearnPort for IndexPurchasesFailPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Ok(access()) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "purchase controls unavailable".to_owned(),
                ))
            })
        }
    }

    struct DenyCoursePort;

    impl LearnPort for DenyCoursePort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct DenyAssignmentPort;

    impl LearnPort for DenyAssignmentPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct DenyLearnerPort;

    impl LearnPort for DenyLearnerPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_worker_startup<'a>(
            &'a self,
            _selection: &'a WorkerSelection,
        ) -> crate::port::Fut<'a, WorkerView> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MineDenyPort;

    impl LearnPort for MineDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            _personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MineOkPort;

    impl LearnPort for MineOkPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                if personal {
                    Ok(AssignmentPage {
                        items: vec![detail("assigned", "", true, false).assignment],
                    })
                } else {
                    Err(LearnError::Unavailable(
                        "Personal assignment list is not available in this workspace.".into(),
                    ))
                }
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false).assignment)) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false))) })
        }
    }

    struct AssignmentAccessDenyPort;

    impl LearnPort for AssignmentAccessDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course("published")],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(Some(course("published"))) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false).assignment)) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MinePurchasesDenyPort;

    impl LearnPort for MinePurchasesDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            _personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: vec![detail("assigned", "", true, false).assignment],
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(Some(detail("assigned", "", true, false).assignment)) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct CourseAllDenyPort;

    impl LearnPort for CourseAllDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct AssignmentAllDenyPort;

    impl LearnPort for AssignmentAllDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    struct MineAllDenyPort;

    impl LearnPort for MineAllDenyPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn list_assignments_personal<'a>(
            &'a self,
            _personal: bool,
        ) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Err(LearnError::Unauthorized) })
        }
    }

    fn render_texts<P: Clone + PartialEq + 'static>(
        root: fn(P) -> Element,
        props: P,
    ) -> Vec<String> {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        let mut dom = VirtualDom::new_with_props(root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    fn count_port() -> (CountPort, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        (CountPort(calls.clone()), calls)
    }

    fn section_props(port: CountPort, section: Option<String>) -> SectionProps {
        SectionProps {
            port: Wrap(Arc::new(port)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section,
        }
    }

    fn calls(calls: &Arc<std::sync::atomic::AtomicUsize>) -> usize {
        calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn learn_course_dirty_tracks_edits_held_and_saved_baseline() {
        let base = LearnCourseDraft::default();
        assert!(!learn_course_dirty(&base, &base, false));
        let mut enrolled = base.clone();
        enrolled.enroll_learner = "p1".to_owned();
        assert!(learn_course_dirty(&enrolled, &base, false));
        let mut due = base.clone();
        due.enroll_due = "2026-02-01".to_owned();
        assert!(learn_course_dirty(&due, &base, false));
        let mut reviewed = base.clone();
        reviewed.review_reason = "Needs work".to_owned();
        assert!(learn_course_dirty(&reviewed, &base, false));
        let mut picked = base.clone();
        picked.review_pick = CourseAction::Reject;
        assert!(learn_course_dirty(&picked, &base, false));
        let mut documented = base.clone();
        documented.doc_picked = true;
        assert!(learn_course_dirty(&documented, &base, false));
        assert!(learn_course_dirty(&base, &base, true));
        assert!(!learn_course_dirty(&enrolled, &enrolled, false));
    }

    #[test]
    fn learn_assignment_dirty_tracks_edits_held_and_saved_baseline() {
        let base = LearnAssignmentDraft::default();
        assert!(!learn_assignment_dirty(&base, &base, false));
        let mut scored = base.clone();
        scored.score = "9000".to_owned();
        assert!(learn_assignment_dirty(&scored, &base, false));
        let mut attended = base.clone();
        attended.attendance = "absent".to_owned();
        assert!(learn_assignment_dirty(&attended, &base, false));
        let mut acted = base.clone();
        acted.action = AssignmentAction::Complete;
        assert!(learn_assignment_dirty(&acted, &base, false));
        let mut revoked = base.clone();
        revoked.revoke_reason = "Issued in error".to_owned();
        assert!(learn_assignment_dirty(&revoked, &base, false));
        let mut elected = base.clone();
        elected.benefit_election = "course".to_owned();
        assert!(learn_assignment_dirty(&elected, &base, false));
        let mut documented = base.clone();
        documented.course_doc_picked = true;
        assert!(learn_assignment_dirty(&documented, &base, false));
        assert!(learn_assignment_dirty(&base, &base, true));
        assert!(!learn_assignment_dirty(&scored, &scored, false));
    }

    #[test]
    fn learn_learner_dirty_tracks_mode_form_held_and_selection() {
        let base = WorkerForm::default();
        assert!(!learn_learner_dirty(&base, &base, false, false, false));
        let mut edited = base.clone();
        edited.legal_name = "Niran Jaidee".to_owned();
        assert!(!learn_learner_dirty(&edited, &base, false, false, false));
        assert!(learn_learner_dirty(&edited, &base, true, false, false));
        assert!(learn_learner_dirty(&base, &base, true, true, false));
        assert!(learn_learner_dirty(&base, &base, false, true, false));
        assert!(learn_learner_dirty(&base, &base, false, false, true));
        assert!(!learn_learner_dirty(&edited, &edited, true, false, false));
    }

    fn worker_view() -> WorkerView {
        WorkerView {
            company_id: "co1".to_owned(),
            available: true,
            schema_available: true,
            context_key: Some("a".repeat(64)),
            account: Some(WorkerAccount {
                id: "acct-1".to_owned(),
                name: "Account".to_owned(),
                email: "a@example.test".to_owned(),
            }),
            person: Some(WorkerPersonRef {
                id: "p-1".to_owned(),
                legal_name: "Niran Jaidee".to_owned(),
                version: 2,
            }),
            engagement: Some(WorkerEngagement {
                id: "eng-1".to_owned(),
                version: 3,
                status: "active".to_owned(),
                branch_id: None,
                department_id: None,
                position_id: None,
                level_id: None,
                manager_person_id: None,
                start_date: "2026-01-01".to_owned(),
                currency: "THB".to_owned(),
                job_title: "Staff".to_owned(),
            }),
            placement: Some(WorkerPlacement {
                id: "place-1".to_owned(),
                status: "scheduled".to_owned(),
                version: 4,
                effective_at: 1_735_689_600_000,
            }),
            readiness: "ready".to_owned(),
            can_prepare: true,
            can_link: true,
            can_preview_placement: true,
            can_submit_placement: true,
            can_cancel_placement: true,
            branches: Vec::<WorkerNamed>::new(),
            departments: Vec::new(),
            levels: Vec::<WorkerNamed>::new(),
            positions: Vec::new(),
            managers: Vec::<WorkerNamed>::new(),
        }
    }

    #[test]
    fn held_course_resume_requires_current_access_version_and_purchase() {
        let err = LearnError::Unavailable("down".to_owned());
        let published = course("published");
        let access = access();
        let held_enroll = plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("enroll plans");
        assert!(enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&published),
            Some(&access),
            Some(&granted())
        ));
        let mut bumped = published.clone();
        bumped.version = 3;
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&course("draft")),
            Some(&access),
            Some(&granted())
        ));
        let mut no_write = access.clone();
        no_write.can_write = false;
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&published),
            Some(&no_write),
            Some(&granted())
        ));
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&err),
            Some(&published),
            Some(&access),
            Some(&without_cap(CAP_LEARNER_REF))
        ));
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!enroll_resumable(
            &Some(held_enroll),
            Some(&conflict),
            Some(&published),
            Some(&access),
            Some(&granted())
        ));
        let draft = course("draft");
        let held_review = plan_course_change_purchased(
            &None,
            &draft,
            &access,
            Some(&granted()),
            CourseAction::Publish,
            "Course ready to publish",
        )
        .expect("review plans");
        assert!(course_change_resumable(
            &Some(held_review.clone()),
            Some(&err),
            Some(&draft),
            Some(&access),
            Some(&granted())
        ));
        let mut bumped_draft = draft.clone();
        bumped_draft.version = 3;
        assert!(!course_change_resumable(
            &Some(held_review.clone()),
            Some(&err),
            Some(&bumped_draft),
            Some(&access),
            Some(&granted())
        ));
        assert!(course_change_stale(
            &Some(held_review.clone()),
            Some(&err),
            Some(&bumped_draft),
            Some(&access),
            Some(&granted())
        ));
        assert!(!course_change_stale(
            &Some(held_review.clone()),
            Some(&err),
            Some(&draft),
            Some(&access),
            Some(&granted())
        ));
        assert!(!course_change_stale(
            &Some(held_review.clone()),
            Some(&LearnError::Conflict("stale".to_owned())),
            Some(&bumped_draft),
            Some(&access),
            Some(&granted())
        ));
        let mut creator = access.clone();
        creator.actor_id = "u2".to_owned();
        assert!(!course_change_resumable(
            &Some(held_review.clone()),
            Some(&err),
            Some(&draft),
            Some(&creator),
            Some(&granted())
        ));
        let no_new = with_cap(CAP_COURSES, ctl(false, true));
        assert!(!course_change_resumable(
            &Some(held_review),
            Some(&err),
            Some(&draft),
            Some(&access),
            Some(&no_new)
        ));
        let held_create = plan_create_course_purchased(
            &None,
            &access,
            Some(&granted()),
            "New course",
            "A new course description",
            "Internal",
            "60",
            "",
        )
        .expect("create plans");
        assert!(create_resumable(
            &Some(held_create.clone()),
            Some(&err),
            Some(&access),
            Some(&granted())
        ));
        let mut other_actor = access.clone();
        other_actor.actor_id = "u9".to_owned();
        assert!(!create_resumable(
            &Some(held_create.clone()),
            Some(&err),
            Some(&other_actor),
            Some(&granted())
        ));
        assert!(!create_resumable(
            &Some(held_create.clone()),
            Some(&err),
            Some(&no_write),
            Some(&granted())
        ));
        assert!(!create_resumable(
            &Some(held_create),
            Some(&err),
            Some(&access),
            Some(&no_new)
        ));
    }

    #[test]
    fn uncertain_held_blocks_fresh_plan_after_scope_change() {
        let down = LearnError::Unavailable("down".to_owned());
        let published = course("published");
        let access = access();
        let held_enroll = plan_enroll_purchased(
            &None,
            &published,
            &access,
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("enroll plans");
        let mut bumped = published.clone();
        bumped.version = 3;
        assert!(!enroll_resumable(
            &Some(held_enroll.clone()),
            Some(&down),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(replay_held(&Some(held_enroll.clone()), Some(&down)));
        assert!(replay_held(
            &Some(held_enroll.clone()),
            Some(&LearnError::Unauthorized)
        ));
        assert!(enroll_stale(
            &Some(held_enroll.clone()),
            Some(&down),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(!enroll_stale(
            &Some(held_enroll.clone()),
            Some(&down),
            Some(&published),
            Some(&access),
            Some(&granted())
        ));
        let fresh = plan_enroll_purchased(
            &Some(held_enroll.clone()),
            &bumped,
            &access,
            Some(&granted()),
            "p1",
            "2026-03-01",
            "Edited reason after failure",
        )
        .expect("edited enroll replans with a fresh key");
        assert_ne!(fresh.key, held_enroll.key);
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!enroll_stale(
            &Some(held_enroll.clone()),
            Some(&conflict),
            Some(&bumped),
            Some(&access),
            Some(&granted())
        ));
        assert!(!replay_held(&Some(held_enroll), Some(&conflict)));
        let held_create = plan_create_course_purchased(
            &None,
            &access,
            Some(&granted()),
            "New course",
            "A new course description",
            "Internal",
            "60",
            "",
        )
        .expect("create plans");
        let mut other_actor = access.clone();
        other_actor.actor_id = "u9".to_owned();
        assert!(!create_resumable(
            &Some(held_create.clone()),
            Some(&down),
            Some(&other_actor),
            Some(&granted())
        ));
        assert!(replay_held(&Some(held_create.clone()), Some(&down)));
        assert!(create_stale(
            &Some(held_create.clone()),
            Some(&down),
            Some(&other_actor),
            Some(&granted())
        ));
        assert!(!create_stale(
            &Some(held_create.clone()),
            Some(&down),
            Some(&access),
            Some(&granted())
        ));
        assert!(!replay_held(&Some(held_create), Some(&conflict)));
    }

    #[test]
    fn course_create_list_refresh_runs_once_per_scope_and_course() {
        let saved = course("draft");
        let tag = course_create_list_refresh(&None, "scope-a", Some(&saved))
            .expect("first create refreshes the list");
        assert_eq!(
            course_create_list_refresh(&Some(tag.clone()), "scope-a", Some(&saved)),
            None
        );
        assert!(
            course_create_list_refresh(&Some(tag), "scope-b", Some(&saved)).is_some()
        );
        assert_eq!(course_create_list_refresh(&None, "scope-a", None), None);
    }

    #[test]
    fn row_pick_blocked_while_held_draft_unconfirmed() {
        let down = LearnError::Unavailable("down".to_owned());
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!pick_blocked(&[]));
        assert!(!pick_blocked(&[false, false]));
        assert!(pick_blocked(&[false, true]));
        let held = plan_enroll_purchased(
            &None,
            &course("published"),
            &access(),
            Some(&granted()),
            "p1",
            "2026-02-01",
            "Required safety training",
        )
        .expect("enroll plans");
        assert!(pick_blocked(&[replay_held(
            &Some(held.clone()),
            Some(&down)
        )]));
        assert!(pick_blocked(&[replay_held(
            &Some(held.clone()),
            Some(&LearnError::Unauthorized)
        )]));
        assert!(!pick_blocked(&[replay_held(
            &Some(held),
            Some(&conflict)
        )]));
        assert!(!pick_blocked(&[replay_held(
            &None::<EnrollDraft>,
            Some(&down)
        )]));
    }

    #[test]
    fn doc_retry_never_clears_unconfirmed_held_draft() {
        assert_eq!(
            doc_retry_action(false, true, true, true),
            DocRetry::Bind
        );
        assert_eq!(doc_retry_action(true, true, false, false), DocRetry::Bind);
        assert_eq!(doc_retry_action(true, false, true, true), DocRetry::Add);
        assert_eq!(
            doc_retry_action(false, false, true, false),
            DocRetry::RefreshOnly
        );
        assert_eq!(
            doc_retry_action(false, false, false, true),
            DocRetry::RefreshOnly
        );
        assert_eq!(
            doc_retry_action(false, false, false, false),
            DocRetry::Fresh
        );
    }

    #[test]
    fn worker_resume_requires_current_flags_source_and_preview() {
        let err = LearnError::Unavailable("down".to_owned());
        let view = worker_view();
        let source = worker_source_of(&view);
        let link = WorkerPrepareDraft {
            source: source.clone(),
            request: WorkerPrepare::Link {
                account_id: "acct-1".to_owned(),
                person_id: "p-1".to_owned(),
                expected_version: 2,
                expected_engagement_version: 3,
                context_key: "a".repeat(64),
                reason: "Link reviewed profile".to_owned(),
            },
            key: "key-1".to_owned(),
        };
        assert!(worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&view),
            WorkerMode::Link
        ));
        assert!(!worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&view),
            WorkerMode::Create
        ));
        let mut no_link = view.clone();
        no_link.can_link = false;
        assert!(!worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&no_link),
            WorkerMode::Link
        ));
        let mut bumped = view.clone();
        bumped.person.as_mut().expect("person").version = 3;
        assert!(!worker_prepare_resumable(
            &Some(link.clone()),
            Some(&err),
            Some(&bumped),
            WorkerMode::Link
        ));
        let conflict = LearnError::Conflict("stale".to_owned());
        assert!(!worker_prepare_resumable(
            &Some(link),
            Some(&conflict),
            Some(&view),
            WorkerMode::Link
        ));
        let mut create_source = source.clone();
        create_source.person_id = None;
        create_source.person_version = None;
        create_source.engagement_version = None;
        let create = WorkerPrepareDraft {
            source: create_source,
            request: WorkerPrepare::Create {
                account_id: "acct-1".to_owned(),
                context_key: "a".repeat(64),
                profile: WorkerProfile {
                    legal_name: "Niran Jaidee".to_owned(),
                    preferred_name: String::new(),
                    email: "a@example.test".to_owned(),
                    phone: String::new(),
                    country_code: "TH".to_owned(),
                    branch_id: "branch-1".to_owned(),
                    department_id: None,
                    job_title: "Staff".to_owned(),
                    employment_type: "salaried".to_owned(),
                    start_date: "2026-01-01".to_owned(),
                    currency: "THB".to_owned(),
                    manager_person_id: None,
                    level_id: None,
                    reason: "Prepare reviewed learner".to_owned(),
                },
            },
            key: "key-1".to_owned(),
        };
        let mut after_create = view.clone();
        after_create.person = Some(WorkerPersonRef {
            id: "person-key-1".to_owned(),
            legal_name: "Niran Jaidee".to_owned(),
            version: 1,
        });
        after_create.engagement = None;
        assert!(worker_prepare_resumable(
            &Some(create.clone()),
            Some(&err),
            Some(&after_create),
            WorkerMode::Create
        ));
        let mut other_person = after_create.clone();
        other_person.person.as_mut().expect("person").id = "person-other".to_owned();
        assert!(!worker_prepare_resumable(
            &Some(create.clone()),
            Some(&err),
            Some(&other_person),
            WorkerMode::Create
        ));
        let mut new_context = after_create.clone();
        new_context.context_key = Some("b".repeat(64));
        assert!(!worker_prepare_resumable(
            &Some(create),
            Some(&err),
            Some(&new_context),
            WorkerMode::Create
        ));
        let request = WorkerPlacementRequest {
            position_id: "pos-1".to_owned(),
            manager_person_id: None,
            effective_at: 1_735_689_600_000,
            timezone: "Asia/Bangkok".to_owned(),
            reason: "Placement reviewed".to_owned(),
            context_key: "a".repeat(64),
        };
        let submit = WorkerSubmitDraft {
            source: source.clone(),
            person_id: "p-1".to_owned(),
            request: request.clone(),
            token: "tok-1".to_owned(),
            key: "key-2".to_owned(),
        };
        let preview = WorkerPreviewState {
            source: source.clone(),
            request: request.clone(),
            preview: WorkerPreview {
                token: "tok-1".to_owned(),
                ready: true,
                blockers: Vec::new(),
            },
        };
        assert!(worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&view),
            Some(&preview)
        ));
        let mut no_submit = view.clone();
        no_submit.can_submit_placement = false;
        assert!(!worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&no_submit),
            Some(&preview)
        ));
        let mut stale_preview = preview.clone();
        stale_preview.preview.token = "tok-2".to_owned();
        assert!(!worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&view),
            Some(&stale_preview)
        ));
        assert!(!worker_submit_resumable(
            &Some(submit.clone()),
            Some(&err),
            Some(&view),
            None
        ));
        let mut bumped_submit = view.clone();
        bumped_submit.person.as_mut().expect("person").version = 3;
        assert!(!worker_submit_resumable(
            &Some(submit),
            Some(&err),
            Some(&bumped_submit),
            Some(&preview)
        ));
        let cancel = WorkerCancelDraft {
            source,
            person_id: "p-1".to_owned(),
            case_id: "place-1".to_owned(),
            expected_version: 4,
            key: "key-3".to_owned(),
        };
        assert!(worker_cancel_resumable(
            &Some(cancel.clone()),
            Some(&err),
            Some(&view)
        ));
        let mut no_cancel = view.clone();
        no_cancel.can_cancel_placement = false;
        assert!(!worker_cancel_resumable(
            &Some(cancel.clone()),
            Some(&err),
            Some(&no_cancel)
        ));
        let mut bumped_cancel = view.clone();
        bumped_cancel.placement.as_mut().expect("placement").version = 5;
        assert!(!worker_cancel_resumable(
            &Some(cancel),
            Some(&err),
            Some(&bumped_cancel)
        ));
    }

    #[test]
    fn record_section_defaults_to_overview_and_rejects_unknown() {
        assert_eq!(record_section(None), Some("overview"));
        assert_eq!(record_section(Some("")), Some("overview"));
        assert_eq!(record_section(Some("overview")), Some("overview"));
        assert_eq!(record_section(Some("history")), None);
        assert_eq!(record_section(Some("Overview")), None);
        assert_eq!(record_section(Some(" overview")), None);
    }

    #[test]
    fn course_record_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            course_section_root,
            section_props(port, Some("history".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Course not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn assignment_record_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_section_root,
            section_props(port, Some("documents".to_owned())),
        );
        assert!(texts
            .iter()
            .any(|text| text.contains("Assignment not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn course_record_section_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(course_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_section_explicit_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(
            course_section_root,
            section_props(port, Some("overview".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_section_denied_shows_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyCoursePort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(course_section_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Enroll a learner")));
    }

    #[test]
    fn assignment_record_section_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(assignment_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_section_explicit_overview_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_section_root,
            section_props(port, Some("overview".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_section_denied_shows_sign_in_without_assignment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyAssignmentPort)),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section: Some("overview".to_owned()),
        };
        let texts = render_texts(assignment_section_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
    }

    #[test]
    fn mine_list_denied_shows_sign_in_without_enrollment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(MineDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
        assert!(!texts.iter().any(|text| text.contains("Search my learning")));
    }

    #[test]
    fn mine_list_shows_personal_enrollments_with_search() {
        let props = SectionProps {
            port: Wrap(Arc::new(MineOkPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(texts.iter().any(|text| text.contains("Niran")));
        assert!(texts.iter().any(|text| text.contains("Search my learning")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
    }

    #[test]
    fn assignment_list_access_denied_shows_sign_in_without_assignment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(AssignmentAccessDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(assignment_list_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search assignments")));
        assert!(!texts.iter().any(|text| text.contains("Filter by state")));
        assert!(!texts.iter().any(|text| text.contains("No assignments yet")));
        assert!(!texts.iter().any(|text| text.contains("Assign course")));
    }

    #[test]
    fn mine_list_purchases_denied_shows_sign_in_without_enrollment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(MinePurchasesDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search my learning")));
        assert!(!texts.iter().any(|text| text.contains("Filter by state")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
    }

    #[test]
    fn course_list_all_denied_shows_single_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(CourseAllDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Search courses")));
        assert!(!texts.iter().any(|text| text.contains("No courses yet")));
        assert!(!texts.iter().any(|text| text.contains("Create a course")));
    }

    #[test]
    fn assignment_list_all_denied_shows_single_sign_in_without_assignment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(AssignmentAllDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(assignment_list_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search assignments")));
        assert!(!texts.iter().any(|text| text.contains("No assignments yet")));
        assert!(!texts.iter().any(|text| text.contains("Assign course")));
    }

    #[test]
    fn mine_list_all_denied_shows_single_sign_in_without_enrollment_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(MineAllDenyPort)),
            holding_slug: "acme".to_owned(),
            id: String::new(),
            section: None,
        };
        let texts = render_texts(mine_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Niran")));
        assert!(!texts.iter().any(|text| text.contains("Search my learning")));
        assert!(!texts.iter().any(|text| text.contains("No enrollments yet")));
    }

    #[test]
    fn learner_record_pane_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(pane_root, section_props(port, None));
        assert!(texts
            .iter()
            .any(|text| text.contains("Prepare a Learning learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn learner_record_pane_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            learner_pane_section_root,
            section_props(port, Some("history".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Learner not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn learner_record_pane_section_overview_delegates_to_pane() {
        let (port, count) = count_port();
        let texts = render_texts(learner_pane_section_root, section_props(port, None));
        assert!(texts
            .iter()
            .any(|text| text.contains("Prepare a Learning learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn learner_settings_denied_shows_sign_in_without_settings_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyLearnerPort)),
            holding_slug: "acme".to_owned(),
            id: "p1".to_owned(),
            section: None,
        };
        let texts = render_texts(learner_settings_root, props);
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(texts
            .iter()
            .any(|text| text.contains("session has expired")));
        assert!(!texts.iter().any(|text| text.contains("Search eligible accounts")));
        assert!(!texts
            .iter()
            .any(|text| text.contains("Review selected Account and Person")));
        assert!(!texts.iter().any(|text| text.contains("Prepare employee profile")));
        assert!(!texts.iter().any(|text| text.contains("Refresh worker status")));
        assert!(!texts
            .iter()
            .any(|text| text.contains("Choose and review an actual Company account")));
    }

    #[test]
    fn course_record_pane_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(course_pane_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_pane_supplement_suppresses_enroll_form() {
        let (port, count) = count_port();
        let texts = render_texts(course_pane_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(!texts.iter().any(|text| text.contains("Enroll a learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_standalone_retains_scoped_enroll_form() {
        let (port, count) = count_port();
        let texts = render_texts(course_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(texts.iter().any(|text| text.contains("Enroll a learner")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn course_record_pane_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            course_pane_section_root,
            section_props(port, Some("history".to_owned())),
        );
        assert!(texts.iter().any(|text| text.contains("Course not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn course_record_pane_section_overview_delegates_to_pane() {
        let (port, count) = count_port();
        let texts = render_texts(course_pane_section_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_pane_delegates_to_record() {
        let (port, count) = count_port();
        let texts = render_texts(assignment_pane_root, section_props(port, None));
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    #[test]
    fn assignment_record_pane_section_unknown_shows_not_found_without_port_calls() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_pane_section_root,
            section_props(port, Some("documents".to_owned())),
        );
        assert!(texts
            .iter()
            .any(|text| text.contains("Assignment not found")));
        assert_eq!(calls(&count), 0);
    }

    #[test]
    fn assignment_record_pane_section_overview_delegates_to_pane() {
        let (port, count) = count_port();
        let texts = render_texts(
            assignment_pane_section_root,
            section_props(port, None),
        );
        assert!(texts.iter().any(|text| text.contains("Safety basics")));
        assert!(calls(&count) > 0);
    }

    struct FailAssignmentPort;

    impl LearnPort for FailAssignmentPort {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move { Err(LearnError::Unavailable("load failed".to_owned())) })
        }
    }

    fn pane_section_props(port: Arc<dyn LearnPort>) -> SectionProps {
        SectionProps {
            port: Wrap(port),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section: Some("overview".to_owned()),
        }
    }

    #[test]
    fn assignment_record_pane_section_unauthorized_shows_sign_in_without_detail() {
        let texts = render_texts(
            assignment_pane_section_root,
            pane_section_props(Arc::new(DenyAssignmentPort)),
        );
        assert!(texts.iter().any(|text| text.contains("Sign-in required")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
    }

    #[test]
    fn assignment_record_pane_section_failure_shows_error_without_partial_detail() {
        let texts = render_texts(
            assignment_pane_section_root,
            pane_section_props(Arc::new(FailAssignmentPort)),
        );
        assert!(texts.iter().any(|text| text.contains("load failed")));
        assert!(texts.iter().any(|text| text.contains("Try again")));
        assert!(!texts.iter().any(|text| text.contains("Safety basics")));
    }

    struct DocFake {
        course: Course,
        detail: AssignmentDetail,
        page: DocumentPage,
        controls: Option<PurchaseControls>,
        upload_ok: bool,
        versions: Arc<std::sync::Mutex<Vec<i64>>>,
        cert_page: DocumentPage,
        cert_versions: Arc<std::sync::Mutex<Vec<i64>>>,
    }

    impl LearnPort for DocFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            let course = self.course.clone();
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            let course = self.course.clone();
            Box::pin(async move { Ok(Some(course)) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            let detail = self.detail.clone();
            Box::pin(async move { Ok(Some(detail)) })
        }

        fn list_course_documents<'a>(
            &'a self,
            _course_id: &'a str,
            expected_version: i64,
        ) -> crate::port::Fut<'a, DocumentPage> {
            self.versions
                .lock()
                .expect("versions lock")
                .push(expected_version);
            let page = self.page.clone();
            Box::pin(async move { Ok(page) })
        }

        fn list_certificate_documents<'a>(
            &'a self,
            _assignment_id: &'a str,
            expected_version: i64,
        ) -> crate::port::Fut<'a, DocumentPage> {
            self.cert_versions
                .lock()
                .expect("cert versions lock")
                .push(expected_version);
            let page = self.cert_page.clone();
            Box::pin(async move { Ok(page) })
        }

        fn document_upload_available<'a>(&'a self) -> crate::port::Fut<'a, bool> {
            let available = self.upload_ok;
            Box::pin(async move { Ok(available) })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Ok(access()) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            let controls = self.controls.clone();
            Box::pin(async move { Ok(controls) })
        }
    }

    struct SummaryFake;

    impl LearnPort for SummaryFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move { Ok(CoursePage { items: Vec::new() }) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<Assignment>> {
            let item = detail("assigned", "", true, false).assignment;
            let found = (id == item.id).then_some(item);
            Box::pin(async move { Ok(found) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "Assignment detail is not available in this workspace.".to_owned(),
                ))
            })
        }

        fn get_workspace_access<'a>(&'a self) -> crate::port::Fut<'a, WorkspaceAccess> {
            Box::pin(async move { Ok(access()) })
        }

        fn get_purchase_controls<'a>(
            &'a self,
        ) -> crate::port::Fut<'a, Option<PurchaseControls>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn assignment_record_root(props: SectionProps) -> Element {
        AssignmentRecord(props.port.0, props.holding_slug, props.id)
    }

    fn doc_page() -> DocumentPage {
        DocumentPage {
            items: vec![crate::port::DocumentSet {
                id: "set-1".to_owned(),
                state: "bound".to_owned(),
                required_count: 0,
                expected_target_version: 2,
                links: vec![DocumentLink {
                    id: "link-1".to_owned(),
                    filename: "workbook.pdf".to_owned(),
                    media_type: "application/pdf".to_owned(),
                    bytes: Some(2048),
                    source_state: Some("available".to_owned()),
                    link_state: "bound".to_owned(),
                    preview_available: true,
                    created_at: 10,
                    expires_at: 999,
                }],
            }],
        }
    }

    fn doc_fake(
        course: Course,
        controls: Option<PurchaseControls>,
        upload_ok: bool,
    ) -> SectionProps {
        let mut shown = detail("in_progress", "", true, false);
        shown.can_read_documents = false;
        shown.can_manage_documents = false;
        SectionProps {
            port: Wrap(Arc::new(DocFake {
                course,
                detail: shown,
                page: doc_page(),
                controls,
                upload_ok,
                versions: Arc::new(std::sync::Mutex::new(Vec::new())),
                cert_page: DocumentPage { items: Vec::new() },
                cert_versions: Arc::new(std::sync::Mutex::new(Vec::new())),
            })),
            holding_slug: "acme".to_owned(),
            id: "a1".to_owned(),
            section: None,
        }
    }

    fn has_text(texts: &[String], needle: &str) -> bool {
        texts.iter().any(|text| text.contains(needle))
    }

    #[test]
    fn assignment_record_renders_readable_course_material_with_manage_form() {
        let texts = render_texts(
            assignment_record_root,
            doc_fake(course("published"), None, true),
        );
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert!(has_text(&texts, "Ready"), "{texts:?}");
        assert!(
            has_text(&texts, "Document (PDF or image, up to 10 MB)"),
            "{texts:?}"
        );
        assert!(has_text(&texts, "Add document"), "{texts:?}");
        assert!(!has_text(&texts, "Completion certificate"), "{texts:?}");
    }

    #[test]
    fn assignment_record_hides_course_material_without_document_read() {
        let mut shown = course("published");
        shown.can_read_documents = false;
        shown.can_manage_documents = false;
        let texts = render_texts(assignment_record_root, doc_fake(shown, None, true));
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Course material"), "{texts:?}");
        assert!(!has_text(&texts, "workbook.pdf"), "{texts:?}");
    }

    #[test]
    fn assignment_record_falls_back_to_assignment_summary_without_detail() {
        let texts = render_texts(
            assignment_record_root,
            SectionProps {
                port: Wrap(Arc::new(SummaryFake)),
                holding_slug: "acme".to_owned(),
                id: "a1".to_owned(),
                section: None,
            },
        );
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(has_text(&texts, "Summary only"), "{texts:?}");
        assert!(!has_text(&texts, "Progress history"), "{texts:?}");
    }

    #[test]
    fn assignment_record_blocks_course_material_without_courses_history() {
        let texts = render_texts(
            assignment_record_root,
            doc_fake(
                course("published"),
                Some(hist(CAP_COURSES, false)),
                false,
            ),
        );
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(
            has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "workbook.pdf"), "{texts:?}");
    }

    #[test]
    fn assignment_record_reads_course_material_without_manage_form_for_readers() {
        let mut shown = course("published");
        shown.can_manage_documents = false;
        let texts = render_texts(assignment_record_root, doc_fake(shown, None, true));
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert!(!has_text(&texts, "Add document"), "{texts:?}");
    }

    #[test]
    fn doc_target_version_follows_returned_page_over_stale_course() {
        let mut page = doc_page();
        assert_eq!(doc_target_version(Some(&page), 2), 2);
        page.items[0].expected_target_version = 7;
        assert_eq!(doc_target_version(Some(&page), 2), 7);
        assert_eq!(doc_target_version(None, 2), 2);
        page.items[0].expected_target_version = 0;
        assert_eq!(doc_target_version(Some(&page), 2), 2);
        assert_eq!(
            course_doc_target_at(Some(&course("published")), None, true, 7),
            Some(("c1".to_owned(), 7))
        );
        assert_eq!(
            course_doc_target_at(Some(&course("published")), None, true, 0),
            None
        );
    }

    fn doc_fake_versioned(
        id: &str,
    ) -> (SectionProps, Arc<std::sync::Mutex<Vec<i64>>>) {
        let versions = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut shown = detail("in_progress", "", true, false);
        shown.can_read_documents = false;
        shown.can_manage_documents = false;
        let mut page = doc_page();
        page.items[0].expected_target_version = 7;
        (
            SectionProps {
                port: Wrap(Arc::new(DocFake {
                    course: course("published"),
                    detail: shown,
                    page,
                    controls: None,
                    upload_ok: false,
                    versions: versions.clone(),
                    cert_page: DocumentPage { items: Vec::new() },
                    cert_versions: Arc::new(std::sync::Mutex::new(Vec::new())),
                })),
                holding_slug: "acme".to_owned(),
                id: id.to_owned(),
                section: None,
            },
            versions,
        )
    }

    fn course_record_root(props: SectionProps) -> Element {
        CourseRecord(props.port.0, props.holding_slug, props.id)
    }

    #[test]
    fn assignment_record_follows_returned_course_document_version() {
        let (props, versions) = doc_fake_versioned("a1");
        let texts = render_texts(assignment_record_root, props);
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert_eq!(*versions.lock().expect("versions lock"), vec![2, 7]);
    }

    #[test]
    fn course_record_follows_returned_course_document_version() {
        let (props, versions) = doc_fake_versioned("c1");
        let texts = render_texts(course_record_root, props);
        assert!(has_text(&texts, "Course material"), "{texts:?}");
        assert!(has_text(&texts, "workbook.pdf"), "{texts:?}");
        assert_eq!(*versions.lock().expect("versions lock"), vec![2, 7]);
    }

    struct CourseCountFake {
        course: Course,
        gets: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl LearnPort for CourseCountFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            let course = self.course.clone();
            Box::pin(async move {
                Ok(CoursePage {
                    items: vec![course],
                })
            })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            self.gets
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let course = self.course.clone();
            Box::pin(async move { Ok(Some(course)) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[derive(Clone)]
    struct CourseSwitchProps {
        first: Wrap,
        second: Wrap,
        gate: Arc<std::sync::atomic::AtomicBool>,
    }

    impl PartialEq for CourseSwitchProps {
        fn eq(&self, other: &Self) -> bool {
            self.first == other.first
                && self.second == other.second
                && Arc::ptr_eq(&self.gate, &other.gate)
        }
    }

    fn course_switch_root(props: CourseSwitchProps) -> Element {
        if props.gate.load(std::sync::atomic::Ordering::Relaxed) {
            CourseRecord(props.second.0, "other".to_owned(), "c1".to_owned())
        } else {
            CourseRecord(props.first.0, "acme".to_owned(), "c1".to_owned())
        }
    }

    #[test]
    fn course_record_deep_link_selects_requested_course_once_per_company() {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        use std::sync::atomic::{AtomicBool, Ordering};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        fn settle(dom: &mut VirtualDom, out: &mut Vec<String>) {
            for _ in 0..48 {
                dom.process_events();
                collect(out, &dom.render_immediate_to_vec());
            }
        }
        let gets_first = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let gets_second = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut second_course = course("published");
        second_course.title = "Privacy".to_owned();
        let gate = Arc::new(AtomicBool::new(false));
        let mut dom = VirtualDom::new_with_props(
            course_switch_root,
            CourseSwitchProps {
                first: Wrap(Arc::new(CourseCountFake {
                    course: course("published"),
                    gets: gets_first.clone(),
                })),
                second: Wrap(Arc::new(CourseCountFake {
                    course: second_course,
                    gets: gets_second.clone(),
                })),
                gate: gate.clone(),
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        settle(&mut dom, &mut texts);
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert_eq!(gets_first.load(Ordering::SeqCst), 1);
        assert_eq!(gets_second.load(Ordering::SeqCst), 0);
        gate.store(true, Ordering::Relaxed);
        dom.mark_all_dirty();
        let mut switched = Vec::new();
        settle(&mut dom, &mut switched);
        assert!(has_text(&switched, "Privacy"), "{switched:?}");
        assert!(!has_text(&switched, "Safety basics"), "{switched:?}");
        assert_eq!(gets_second.load(Ordering::SeqCst), 1);
        assert_eq!(gets_first.load(Ordering::SeqCst), 1);
    }

    struct IdFake {
        course_gets: Arc<std::sync::Mutex<Vec<String>>>,
        assignment_gets: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl LearnPort for IdFake {
        fn list_courses<'a>(&'a self) -> crate::port::Fut<'a, CoursePage> {
            Box::pin(async move {
                Ok(CoursePage {
                    items: Vec::new(),
                })
            })
        }

        fn get_course<'a>(&'a self, id: &'a str) -> crate::port::Fut<'a, Option<Course>> {
            self.course_gets
                .lock()
                .expect("course gets lock")
                .push(id.to_owned());
            let mut found = course("published");
            found.id = id.to_owned();
            found.title = format!("Course {id}");
            Box::pin(async move { Ok(Some(found)) })
        }

        fn list_assignments<'a>(&'a self) -> crate::port::Fut<'a, AssignmentPage> {
            Box::pin(async move {
                Ok(AssignmentPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Assignment>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_assignment_detail<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<AssignmentDetail>> {
            self.assignment_gets
                .lock()
                .expect("assignment gets lock")
                .push(id.to_owned());
            let mut found = detail("assigned", "", true, false);
            found.assignment.id = id.to_owned();
            found.assignment.course_title = format!("Course {id}");
            Box::pin(async move { Ok(Some(found)) })
        }
    }

    #[derive(Clone)]
    struct IdSwitchProps {
        port: Wrap,
        gate: Arc<std::sync::atomic::AtomicBool>,
    }

    impl PartialEq for IdSwitchProps {
        fn eq(&self, other: &Self) -> bool {
            self.port == other.port && Arc::ptr_eq(&self.gate, &other.gate)
        }
    }

    fn course_id_switch_root(props: IdSwitchProps) -> Element {
        if props.gate.load(std::sync::atomic::Ordering::Relaxed) {
            CourseRecord(props.port.0, "acme".to_owned(), "c2".to_owned())
        } else {
            CourseRecord(props.port.0, "acme".to_owned(), "c1".to_owned())
        }
    }

    fn assignment_id_switch_root(props: IdSwitchProps) -> Element {
        if props.gate.load(std::sync::atomic::Ordering::Relaxed) {
            AssignmentRecord(props.port.0, "acme".to_owned(), "a2".to_owned())
        } else {
            AssignmentRecord(props.port.0, "acme".to_owned(), "a1".to_owned())
        }
    }

    #[test]
    fn course_record_id_switch_refetches_new_course() {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        use std::sync::atomic::{AtomicBool, Ordering};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        fn settle(dom: &mut VirtualDom, out: &mut Vec<String>) {
            for _ in 0..48 {
                dom.process_events();
                collect(out, &dom.render_immediate_to_vec());
            }
        }
        let course_gets = Arc::new(std::sync::Mutex::new(Vec::new()));
        let gate = Arc::new(AtomicBool::new(false));
        let mut dom = VirtualDom::new_with_props(
            course_id_switch_root,
            IdSwitchProps {
                port: Wrap(Arc::new(IdFake {
                    course_gets: course_gets.clone(),
                    assignment_gets: Arc::new(std::sync::Mutex::new(Vec::new())),
                })),
                gate: gate.clone(),
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        settle(&mut dom, &mut texts);
        assert!(has_text(&texts, "Course c1"), "{texts:?}");
        assert_eq!(
            *course_gets.lock().expect("course gets lock"),
            vec!["c1".to_owned()]
        );
        gate.store(true, Ordering::Relaxed);
        dom.mark_all_dirty();
        let mut switched = Vec::new();
        settle(&mut dom, &mut switched);
        assert!(has_text(&switched, "Course c2"), "{switched:?}");
        assert!(!has_text(&switched, "Course c1"), "{switched:?}");
        let gets = course_gets.lock().expect("course gets lock");
        assert!(
            gets.len() >= 2 && gets[0] == "c1" && gets[1..].iter().all(|get| get == "c2"),
            "{gets:?}"
        );
    }

    #[test]
    fn assignment_record_id_switch_refetches_new_assignment() {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        use std::sync::atomic::{AtomicBool, Ordering};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        fn settle(dom: &mut VirtualDom, out: &mut Vec<String>) {
            for _ in 0..48 {
                dom.process_events();
                collect(out, &dom.render_immediate_to_vec());
            }
        }
        let assignment_gets = Arc::new(std::sync::Mutex::new(Vec::new()));
        let gate = Arc::new(AtomicBool::new(false));
        let mut dom = VirtualDom::new_with_props(
            assignment_id_switch_root,
            IdSwitchProps {
                port: Wrap(Arc::new(IdFake {
                    course_gets: Arc::new(std::sync::Mutex::new(Vec::new())),
                    assignment_gets: assignment_gets.clone(),
                })),
                gate: gate.clone(),
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        settle(&mut dom, &mut texts);
        assert!(has_text(&texts, "Course a1"), "{texts:?}");
        assert_eq!(
            *assignment_gets.lock().expect("assignment gets lock"),
            vec!["a1".to_owned()]
        );
        gate.store(true, Ordering::Relaxed);
        dom.mark_all_dirty();
        let mut switched = Vec::new();
        settle(&mut dom, &mut switched);
        assert!(has_text(&switched, "Course a2"), "{switched:?}");
        assert!(!has_text(&switched, "Course a1"), "{switched:?}");
        let gets = assignment_gets.lock().expect("assignment gets lock");
        assert!(
            gets.len() >= 2 && gets[0] == "a1" && gets[1..].iter().all(|get| get == "a2"),
            "{gets:?}"
        );
    }

    #[test]
    fn certificate_doc_target_at_follows_returned_version() {
        let shown = detail("completed", "", true, false);
        assert_eq!(
            certificate_doc_target_at(&shown, None, true, 9),
            Some(("a1".to_owned(), 9))
        );
        assert_eq!(certificate_doc_target_at(&shown, None, true, 0), None);
        assert_eq!(certificate_doc_target_at(&shown, None, false, 9), None);
        let denied = hist(CAP_CERTIFICATES, false);
        assert_eq!(
            certificate_doc_target_at(&shown, Some(&denied), true, 9),
            None
        );
    }

    fn doc_fake_cert_versioned() -> (SectionProps, Arc<std::sync::Mutex<Vec<i64>>>) {
        let cert_versions = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut shown_course = course("published");
        shown_course.can_read_documents = false;
        shown_course.can_manage_documents = false;
        let mut page = doc_page();
        page.items[0].expected_target_version = 9;
        page.items[0].links[0].filename = "certificate.pdf".to_owned();
        (
            SectionProps {
                port: Wrap(Arc::new(DocFake {
                    course: shown_course,
                    detail: detail("completed", "All staff", true, false),
                    page: doc_page(),
                    controls: None,
                    upload_ok: false,
                    versions: Arc::new(std::sync::Mutex::new(Vec::new())),
                    cert_page: page,
                    cert_versions: cert_versions.clone(),
                })),
                holding_slug: "acme".to_owned(),
                id: "a1".to_owned(),
                section: None,
            },
            cert_versions,
        )
    }

    #[test]
    fn assignment_record_follows_returned_certificate_document_version() {
        let (props, versions) = doc_fake_cert_versioned();
        let texts = render_texts(assignment_record_root, props);
        assert!(has_text(&texts, "Completion certificate"), "{texts:?}");
        assert!(has_text(&texts, "certificate.pdf"), "{texts:?}");
        assert!(!has_text(&texts, "Course material"), "{texts:?}");
        assert_eq!(
            *versions.lock().expect("cert versions lock"),
            vec![2, 9]
        );
    }

    fn held_docs_root(props: SectionProps) -> Element {
        let port = props.port.0.clone();
        documents_block(
            "Course material",
            None,
            false,
            false,
            None,
            Callback::new(|_: ()| {}),
            Some(DocumentManageView {
                input_id: "lrn-held-doc-file".to_owned(),
                available: true,
                file_name: Some("workbook.pdf · 2048 bytes".to_owned()),
                pick_error: None,
                busy: false,
                held: true,
                stale: false,
                saved: false,
                bindable_set: None,
                error: None,
                handlers: DocumentManageHandlers {
                    pick: Callback::new(|_| {}),
                    submit: Callback::new(|_: ()| {}),
                    bind: Callback::new(|_| {}),
                    retry: Callback::new(|_: ()| {}),
                    dismiss: Callback::new(|_: ()| {}),
                },
            }),
            &port,
        )
    }

    #[test]
    fn learn_index_opens_courses_landing() {
        let (port, _) = count_port();
        let texts = render_texts(learn_index_root, section_props(port, None));
        assert!(has_text(&texts, "Courses"), "{texts:?}");
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Learn home"), "{texts:?}");
    }

    #[test]
    fn learn_index_unauthorized_shows_sign_in_denial() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexDenyPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "Loading course options"), "{texts:?}");
    }

    #[test]
    fn learn_index_access_denied_shows_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexAccessDenyPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "No courses yet"), "{texts:?}");
    }

    #[test]
    fn learn_index_both_denied_shows_single_sign_in_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexBothDenyPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert_eq!(
            texts
                .iter()
                .filter(|text| text.as_str() == "Sign-in required")
                .count(),
            1,
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "No courses yet"), "{texts:?}");
    }

    #[test]
    fn learn_index_package_required_shows_package_denial_without_course_leak() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexPackagePort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(
            has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "No courses yet"), "{texts:?}");
    }

    #[test]
    fn learn_index_access_failure_shows_error_without_create_loading() {
        let (port, _) = count_port();
        let texts = render_texts(learn_index_root, section_props(port, None));
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(
            has_text(&texts, "Learning workspace access is not available"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Loading course options"), "{texts:?}");
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
    }

    #[test]
    fn learn_index_purchases_failure_shows_error_without_package_denial() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexPurchasesFailPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_index_root, props);
        assert!(has_text(&texts, "Safety basics"), "{texts:?}");
        assert!(
            has_text(&texts, "purchase controls unavailable"),
            "{texts:?}"
        );
        assert!(
            !has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Create a course"), "{texts:?}");
        assert!(!has_text(&texts, "Loading course options"), "{texts:?}");
    }

    #[test]
    fn course_record_section_denied_hides_enrollment_progress() {
        let props = SectionProps {
            port: Wrap(Arc::new(DenyCoursePort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(course_section_root, props);
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Enrollment progress"), "{texts:?}");
        assert!(!has_text(&texts, "No enrollments for this course yet"), "{texts:?}");
        assert!(!has_text(&texts, "Loading enrollment progress"), "{texts:?}");
    }

    #[test]
    fn learn_home_purchases_failure_shows_error_without_package_denial() {
        let props = SectionProps {
            port: Wrap(Arc::new(IndexPurchasesFailPort)),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
            section: None,
        };
        let texts = render_texts(learn_home_root, props);
        assert!(
            has_text(&texts, "purchase controls unavailable"),
            "{texts:?}"
        );
        assert!(
            !has_text(&texts, "does not include this Learning command"),
            "{texts:?}"
        );
    }

    #[test]
    fn held_document_action_offers_retry_without_dismiss() {
        let (port, _) = count_port();
        let texts = render_texts(held_docs_root, section_props(port, None));
        assert!(
            has_text(&texts, "Retry submitted document action"),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text == "Dismiss"), "{texts:?}");
    }

    #[test]
    fn submit_busy_blocks_rapid_second_activation() {
        assert!(submit_busy(true));
        assert!(!submit_busy(false));
    }

    #[derive(Clone, PartialEq)]
    struct RoleProps {
        valid_input: bool,
        notice_access_changed: bool,
        holding_routing: bool,
        audience: String,
        company_id: String,
        target: String,
        product_label: String,
        th: bool,
        choices: Option<Result<WorkRoleChoices, LearnError>>,
    }

    fn role_root(props: RoleProps) -> Element {
        ChooseWorkRole(
            props.valid_input,
            props.notice_access_changed,
            props.holding_routing,
            props.audience,
            props.company_id,
            props.target,
            props.product_label,
            props.th,
            props.choices,
        )
    }

    fn role_choices(target: Option<String>) -> WorkRoleChoices {
        WorkRoleChoices {
            company_name: "Acme Co".to_owned(),
            revision: 7,
            selected_id: None,
            target,
            options: vec![WorkRoleOption {
                assignment_id: "asg-1".to_owned(),
                assignment_version: 3,
                label: "Holding owner".to_owned(),
                purchase_purpose: "history".to_owned(),
                source_record: false,
            }],
        }
    }

    fn role_props(choices: Option<Result<WorkRoleChoices, LearnError>>) -> RoleProps {
        RoleProps {
            valid_input: true,
            notice_access_changed: false,
            holding_routing: true,
            audience: "learn".to_owned(),
            company_id: "co1".to_owned(),
            target: "/holdings/acme/learn".to_owned(),
            product_label: "Learn".to_owned(),
            th: false,
            choices,
        }
    }

    #[test]
    fn choose_work_role_ready_lists_versioned_choice() {
        let texts = render_texts(
            role_root,
            role_props(Some(Ok(role_choices(None)))),
        );
        assert!(has_text(&texts, "Choose a work role"), "{texts:?}");
        assert!(has_text(&texts, "Acme Co"), "{texts:?}");
        assert!(has_text(&texts, "Holding owner"), "{texts:?}");
        assert!(has_text(&texts, "History only"), "{texts:?}");
        assert!(has_text(&texts, "Use this role"), "{texts:?}");
        assert!(has_text(&texts, "/launch?app=learn"), "{texts:?}");
        assert!(has_text(&texts, "asg-1"), "{texts:?}");
        assert!(has_text(&texts, "companyId"), "{texts:?}");
        assert!(has_text(&texts, "co1"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_unauthorized_grants_no_surface() {
        let texts = render_texts(
            role_root,
            role_props(Some(Err(LearnError::Unauthorized))),
        );
        assert!(has_text(&texts, "Sign-in required"), "{texts:?}");
        assert!(!has_text(&texts, "Holding owner"), "{texts:?}");
        assert!(!has_text(&texts, "Use this role"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_lookup_failure_grants_no_surface() {
        for error in [LearnError::NotFound, LearnError::PackageRequired] {
            let texts = render_texts(role_root, role_props(Some(Err(error))));
            assert!(
                has_text(&texts, "No current role and package can open this page"),
                "{texts:?}"
            );
            assert!(!has_text(&texts, "Use this role"), "{texts:?}");
        }
        let texts = render_texts(
            role_root,
            role_props(Some(Err(LearnError::Unavailable(
                "lookup down".to_owned(),
            )))),
        );
        assert!(has_text(&texts, "lookup down"), "{texts:?}");
        assert!(!has_text(&texts, "Use this role"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_denies_invalid_input() {
        let mut props = role_props(Some(Ok(role_choices(None))));
        props.valid_input = false;
        let texts = render_texts(role_root, props);
        assert!(has_text(&texts, "That record was not found."), "{texts:?}");
        assert!(!has_text(&texts, "Holding owner"), "{texts:?}");
    }

    #[test]
    fn choose_work_role_live_target_redirects_unless_access_changed() {
        let texts = render_texts(
            role_root,
            role_props(Some(Ok(role_choices(Some(
                "/holdings/acme/learn".to_owned(),
            ))))),
        );
        assert!(has_text(&texts, "companyId=co1"), "{texts:?}");
        assert!(!has_text(&texts, "Use this role"), "{texts:?}");
        let mut props = role_props(Some(Ok(role_choices(Some(
            "/holdings/acme/learn".to_owned(),
        )))));
        props.notice_access_changed = true;
        let texts = render_texts(role_root, props);
        assert!(
            has_text(&texts, "Your access or selected role changed"),
            "{texts:?}"
        );
        assert!(has_text(&texts, "Use this role"), "{texts:?}");
    }

    #[test]
    fn work_role_access_label_follows_purpose() {
        assert_eq!(work_role_access_label("new-work", false, false), None);
        assert_eq!(
            work_role_access_label("history", false, false),
            Some("History only")
        );
        assert_eq!(
            work_role_access_label("settle-existing", false, false),
            Some("Existing work and history")
        );
        assert_eq!(
            work_role_access_label("new-work", true, false),
            Some("Authorized work")
        );
        assert_eq!(work_role_launch_action(false, "learn"), "/launch");
        assert_eq!(
            work_role_launch_action(true, "learn"),
            "/launch?app=learn"
        );
    }
}
