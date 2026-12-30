#[cfg(test)]
use std::collections::{BTreeMap, HashMap};

use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

#[cfg(test)]
use crate::port::{AccountOption, Asset, AssetDetailView, AssetEvent, AssetPage, AssetWorkspaceView, AssetsError, DocBind, DocLink, DocSet, DocWithdraw, DowntimeEvidence, FinancialAsset, FinancialDecideOutcome, FinancialDecideRequest, FinancialDepreciateOutcome, FinancialDepreciateRequest, FinancialDepreciation, FinancialDetailView, FinancialDisposal, FinancialLink, FinancialPage, FinancialPrerequisites, LIST_PAGE_SIZE, MaintenanceReference, NodeOption, Occurrence, PeriodOption, PlaceRequest, Plan, PlanDetailView, PlanPage, RetireRequest, Work, WorkAssetOption, WorkChangeRequest, WorkDetailView, WorkJournalView, WorkOutcome, WorkPage};

#[cfg(test)]
use crate::financial::{FinancialDone, financial_done_matches};

#[cfg(test)]
use crate::shared::{scoped_key};

pub use crate::shared::{Custody, PLAN_OVERLAY_CSS, RECORD_UNAVAILABLE_TEXT, Row, View, assign_dirty, blocked_reason_text, complete_input_error, condition_dirty, create_blocker, create_branches, create_departments, create_finance_options, create_input_error, create_key, ctx_scope, datetime_input_text, discard_clears, docs_dirty, drawer_dirty, error_line, finance_candidate, guard_close, has_next_page, holding_slug_ok, home_entry_block, home_work_retry_visible, journal_href, kept_drawer_pick, kept_pick, link_dirty, linked_asset_status, linked_register_rows, milli_text, minor_decimal, money, named, named_detail, next_shown, plan_action_dirty, plan_focus_after_close, plan_focus_script, plan_overlay_id, plan_row_dom_id, port_scope, reason_dirty, record_id_ok, record_section, record_sections, record_unavailable, register_href, register_href_filtered, register_prompt_detail, register_prompt_trusted, register_prompt_visible, retained_block_reason, retry_after_reject, retryable, revise_dirty, same_pick, schedule_input_error, scheduled_label, scheduled_text, shown_count, sign_in_href, support_issue_href, view, work_datetime_ms, work_dirty, work_reason_error};

pub use crate::assets::{AssetList, AssetListInitial, AssetRecord, AssetsHome, asset_event_row, asset_matches, asset_page_rows, asset_page_rows_filtered, asset_pick_after_detail, asset_row, asset_rows, register_assets, register_categories, register_cleared_query, register_facet_union, register_filter_from_query, register_server_query, register_statuses, register_unit_known, register_unit_label, register_unit_options, register_workspace_categories, register_workspace_statuses, selected_asset_detail};

pub use crate::custody::{RETIRE_RELOAD_TEXT, approve_blocker, condition_blocker, condition_input_error, condition_key, current_custody_event, custody_assets, custody_counts, custody_history_rows, custody_label, custody_row, link_blocker, link_candidates, link_input_error, link_key, pending_retirement_request, place_blocker, place_error_field, place_input_error, place_intent_error, place_key, place_retry_blocked, place_stale_blocker, retire_blocker, retire_input_error, retire_key, retire_reload_required, retire_renewable, retire_stale_blocker, retire_submit, retire_submit_blocked, retirement_history_rows, retirement_readback_confirmed};

pub use crate::docs::{DocFile, DocUp, doc_active, doc_bindable, doc_current, doc_hash, doc_history, doc_key, doc_link_row, doc_link_state, doc_max_files, doc_ready, doc_ready_count, doc_up_error, doc_up_retry_error, doc_upload_blocker, same_doc_bind, same_doc_up, same_doc_withdraw};

pub use crate::downtime::{DOWNTIME_WINDOW_MS, downtime_default_from, downtime_duration, downtime_input_error, downtime_next_cursor, downtime_row, downtime_window, downtime_work_id, openable_downtime};

pub use crate::financial::{FinancialIntent, FinancialList, FinancialRecord, FinancialSetupIntent, account_row, chart_row, depreciation_row, disposal_blocker, disposal_journal_receipt, disposal_record_text, disposal_row, disposal_rows, disposal_stale_blocker, finance_asset_href, finance_card_visible, financial_account_input_error, financial_account_label, financial_account_options, financial_action_blocker, financial_action_label, financial_asset_input_error, financial_chart_input_error, financial_create_blocker, financial_decision_label, financial_depreciate_input_error, financial_disposal_input_error, financial_error_line, financial_event_row, financial_journal_links, financial_key, financial_link_row, financial_matches, financial_month_ordinal, financial_next_month, financial_open_periods, financial_page_rows_filtered, financial_period_input_error, financial_pick_after_detail, financial_rate_input_error, financial_recognize_input_error, financial_row, financial_rows, financial_setup_blocker, financial_setup_label, financial_statuses, matching_financial, period_row, prerequisites_blocker, rate_row, same_create_financial, same_financial_intent, same_financial_setup_intent, selected_financial_detail};

pub use crate::plans::{PlanIntent, PlanList, PlanRecord, create_plan_blocker, generated_occurrences, matching_plans, occurrence_row, plan_action_blocker, plan_action_label, plan_after_status, plan_allowed_actions, plan_blocker, plan_is_owner, plan_key, plan_matches, plan_page_rows, plan_page_rows_filtered, plan_pick_after_detail, plan_priorities, plan_row, plan_rows, plan_save_input_error, plan_states, revise_blocker, same_create_plan, same_plan_intent, same_revise_plan, selected_plan_detail};

pub use crate::work::{ChooseWorkRole, WORK_ROLE_CHANGED_TEXT, WORK_ROLE_NONE_TEXT, WorkIntent, WorkList, WorkListStatus, WorkRecord, WorkRoleChoices, WorkRoleOption, WorkRoleView, completion_outcome, consumption_row, create_work_blocker, create_work_input_error, issue_blocker, issue_input_error, kept_work_drawer_pick, lot_label, maintenance_blocked_event, maintenance_blocked_readback, maintenance_detail_matches, maintenance_reference_row, maintenance_resumed_event, maintenance_resumed_readback, maintenance_retained_block_event, maintenance_started_event, maintenance_started_readback, maintenance_terminal_event, maintenance_terminal_readback, maintenance_work_id, matching_work, openable_maintenance, picked_maintenance, quantity_milli_of, resume_closed, same_create_work, same_work_intent, selected_maintenance_detail, selected_maintenance_history, selected_work_detail, spare_choice_label, spare_choices, spare_journal_links, spare_lots_for, work_action_blocker, work_action_label, work_after_status, work_allowed_actions, work_asset_label, work_blocker, work_can_act, work_done_matches, work_is_owner, work_key, work_linked, work_matches, work_page_rows, work_page_rows_filtered, work_pick_after_detail, work_priorities, work_role_access_label, work_role_choose_path, work_role_launch_action, work_role_launch_path, work_role_sign_in_path, work_role_view, work_role_visible, work_row, work_rows, work_states};

#[cfg(test)]
mod place_error_tests {
    use super::*;

    #[test]
    fn place_error_field_maps_each_field_message() {
        assert_eq!(
            place_error_field(place_input_error("", "", "").unwrap()),
            Some("ast-custodian")
        );
        assert_eq!(
            place_error_field(place_input_error("x", "person-1", "because").unwrap()),
            Some("ast-placement")
        );
        assert_eq!(
            place_error_field(place_input_error("Bay 4", "person-1", "no").unwrap()),
            Some("ast-reason")
        );
        assert_eq!(place_error_field("Retry the submitted custody assignment first, or refresh the record to start again."), None);
        assert_eq!(place_error_field(""), None);
    }
}

#[cfg(test)]
mod place_stale_tests {
    use super::*;

    fn view(version: i64, custodian_id: &str) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: "ast1".to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 0,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "in_service".to_owned(),
                placement: "Bay 2".to_owned(),
                custodian: "Nok".to_owned(),
            },
            version,
            custodian_id: custodian_id.to_owned(),
            can_create: true,
            register_settle_existing: None,
            can_review: false,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: "u1".to_owned(),
            retire_requester: String::new(),
            history: Vec::new(),
            maintenance: Vec::new(),
            linked_finance: None,
        }
    }

    fn held(version: i64) -> PlaceRequest {
        PlaceRequest {
            expected_version: version,
            placement: "Bay 2".to_owned(),
            custodian_id: "u1".to_owned(),
            reason: "New bay".to_owned(),
            idempotency_key: "assets-place-test".to_owned(),
        }
    }

    #[test]
    fn stale_intent_after_custodian_change_needs_refresh() {
        let held = held(3);
        let changed = view(4, "u2");
        let message = place_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
        assert!(message.contains("start again"));
    }

    #[test]
    fn stale_receipt_after_later_change_needs_reload() {
        let held = held(3);
        let later = view(5, "u2");
        let message = place_stale_blocker(&later, Some(&held), Some(4)).expect("stale receipt");
        assert!(message.contains("Reload the record"));
    }

    #[test]
    fn retry_blocked_while_pending_or_unknown() {
        let conflict = AssetsError::Conflict(String::new());
        let unknown = AssetsError::Unavailable("down".to_owned());
        assert!(place_retry_blocked(true, Some(&conflict)));
        assert!(place_retry_blocked(false, Some(&unknown)));
        assert!(place_retry_blocked(true, Some(&unknown)));
        assert!(!place_retry_blocked(false, Some(&conflict)));
        assert!(!place_retry_blocked(
            false,
            Some(&AssetsError::Invalid("x".to_owned()))
        ));
        assert!(!place_retry_blocked(false, None));
    }

    #[test]
    fn current_intent_and_receipt_are_not_stale() {
        let held = held(3);
        assert_eq!(place_stale_blocker(&view(3, "u2"), Some(&held), None), None);
        assert_eq!(
            place_stale_blocker(&view(4, "u1"), Some(&held), Some(4)),
            None
        );
    }
}

#[cfg(test)]
mod retire_stale_tests {
    use super::*;

    fn view(version: i64, retire_requester: &str) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: "ast1".to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 0,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "retirement_pending".to_owned(),
                placement: "Bay 2".to_owned(),
                custodian: "Nok".to_owned(),
            },
            version,
            custodian_id: "u1".to_owned(),
            can_create: true,
            register_settle_existing: None,
            can_review: true,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: "u9".to_owned(),
            retire_requester: retire_requester.to_owned(),
            history: Vec::new(),
            maintenance: Vec::new(),
            linked_finance: None,
        }
    }

    fn held(version: i64) -> RetireRequest {
        RetireRequest {
            expected_version: version,
            reason: "Surplus to requirement".to_owned(),
            idempotency_key: "assets-retire-test".to_owned(),
        }
    }

    #[test]
    fn stale_intent_after_requester_change_needs_refresh() {
        let held = held(3);
        let changed = view(4, "u9");
        let message = retire_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
        assert!(message.contains("start again"));
    }

    #[test]
    fn stale_receipt_after_later_change_needs_reload() {
        let held = held(3);
        let later = view(5, "u2");
        let message = retire_stale_blocker(&later, Some(&held), Some(4)).expect("stale receipt");
        assert!(message.contains("Reload the record"));
    }

    #[test]
    fn current_intent_and_receipt_are_not_stale() {
        let held = held(3);
        assert_eq!(
            retire_stale_blocker(&view(3, "u2"), Some(&held), None),
            None
        );
        assert_eq!(
            retire_stale_blocker(&view(4, "u2"), Some(&held), Some(4)),
            None
        );
    }
}

#[cfg(test)]
mod disposal_stale_tests {
    use super::*;

    fn disposal(id: &str, version: i64, asset_version: i64) -> FinancialDisposal {
        FinancialDisposal {
            id: id.to_owned(),
            asset_id: "fa1".to_owned(),
            status: "draft".to_owned(),
            version,
            asset_version,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 50000,
            journal_id: None,
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: true,
            can_cancel: true,
        }
    }

    fn held(
        id: &str,
        asset_version: i64,
        expected_version: i64,
    ) -> (String, bool, FinancialDecideRequest) {
        (
            id.to_owned(),
            true,
            FinancialDecideRequest {
                asset_id: "fa1".to_owned(),
                asset_version,
                expected_version,
                reason: "Reviewed".to_owned(),
                idempotency_key: "assets-decide-test".to_owned(),
            },
        )
    }

    #[test]
    fn stale_intent_after_disposal_change_needs_refresh() {
        let held = held("d1", 2, 1);
        let changed = disposal("d1", 2, 2);
        let message = disposal_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
        assert!(message.contains("start again"));
    }

    #[test]
    fn stale_intent_after_asset_change_needs_refresh() {
        let held = held("d1", 2, 1);
        let changed = disposal("d1", 1, 3);
        let message = disposal_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
    }

    #[test]
    fn stale_intent_after_picker_switch_needs_refresh() {
        let held = held("d1", 2, 1);
        let changed = disposal("d2", 1, 2);
        assert!(disposal_stale_blocker(&changed, Some(&held), None).is_some());
    }

    #[test]
    fn stale_receipt_after_later_change_needs_reload() {
        let held = held("d1", 2, 1);
        let later = disposal("d1", 3, 3);
        let message =
            disposal_stale_blocker(&later, Some(&held), Some(2)).expect("stale receipt");
        assert!(message.contains("Reload the record"));
    }

    #[test]
    fn current_intent_and_receipt_are_not_stale() {
        let held = held("d1", 2, 1);
        assert_eq!(
            disposal_stale_blocker(&disposal("d1", 1, 2), Some(&held), None),
            None
        );
        assert_eq!(
            disposal_stale_blocker(&disposal("d1", 2, 3), Some(&held), Some(2)),
            None
        );
        assert_eq!(
            disposal_stale_blocker(&disposal("d1", 9, 9), None, None),
            None
        );
    }
}

#[cfg(test)]
mod work_role_tests {
    use super::*;

    fn option(id: &str, version: i64, label: &str) -> WorkRoleOption {
        WorkRoleOption {
            assignment_id: id.to_owned(),
            assignment_version: version,
            label: label.to_owned(),
            purchase_purpose: "history".to_owned(),
            source_record: false,
        }
    }

    fn choices(company_id: &str, target: Option<String>) -> WorkRoleChoices {
        WorkRoleChoices {
            company_id: company_id.to_owned(),
            company_name: "Acme Co".to_owned(),
            revision: 7,
            selected_id: None,
            target,
            options: vec![
                option("asg-1", 3, "Holding owner"),
                option("asg-2", 1, " "),
                option("asg-3", 0, "Stale"),
                option("", 1, "Blank id"),
            ],
        }
    }

    #[test]
    fn work_role_denied_states_grant_no_surface() {
        let ready = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(false, false, "co1", "/holdings/acme/assets", Some(&ready)),
            WorkRoleView::Denied
        ));
        for error in [AssetsError::Forbidden, AssetsError::NotFound] {
            let denied = Err(error);
            assert!(matches!(
                work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&denied)),
                WorkRoleView::Empty
            ));
        }
        let signed_out = Err(AssetsError::Unauthorized);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&signed_out)),
            WorkRoleView::SignIn
        ));
        let foreign = Ok(choices("co-other", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&foreign)),
            WorkRoleView::Empty
        ));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", None),
            WorkRoleView::Wait
        ));
        let down = Err(AssetsError::Unavailable("lookup down".to_owned()));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&down)),
            WorkRoleView::Fail(_)
        ));
    }

    #[test]
    fn work_role_visible_filters_stale_options_and_foreign_company() {
        let owned = choices("co1", None);
        let visible = work_role_visible(&owned, "co1");
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].assignment_id, "asg-1");
        assert!(work_role_visible(&owned, "co-other").is_empty());
        assert!(work_role_visible(&owned, "").is_empty());
    }

    #[test]
    fn work_role_live_target_redirects_unless_access_changed() {
        let live = Ok(choices("co1", Some("/holdings/acme/assets".to_owned())));
        match work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&live)) {
            WorkRoleView::Redirect(path) => {
                assert_eq!(path, "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fassets")
            }
            _ => panic!("expected redirect"),
        }
        assert!(matches!(
            work_role_view(true, true, "co1", "/holdings/acme/assets", Some(&live)),
            WorkRoleView::Ready(_)
        ));
        let foreign_live = Ok(choices("co-other", Some("/holdings/acme/assets".to_owned())));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&foreign_live)),
            WorkRoleView::Empty
        ));
        let mut stale = choices("co1", Some("/holdings/acme/assets".to_owned()));
        stale.revision = -1;
        let stale_live = Ok(stale);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&stale_live)),
            WorkRoleView::Empty
        ));
        let unchosen = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&unchosen)),
            WorkRoleView::Ready(_)
        ));
    }

    #[test]
    fn work_role_paths_and_access_labels_follow_owner_contract() {
        assert_eq!(
            work_role_sign_in_path("co1", "/holdings/acme/assets"),
            "/sso/start?next=%2Flaunch%3FcompanyId%3Dco1%26next%3D%252Fholdings%252Facme%252Fassets"
        );
        assert_eq!(work_role_launch_action(true, "assets"), "/launch?app=assets");
        assert_eq!(work_role_launch_action(false, "assets"), "/launch");
        assert_eq!(work_role_launch_action(true, " "), "/launch");
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/assets", true),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fassets&notice=access-changed"
        );
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/assets", false),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fassets"
        );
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
        assert_eq!(
            work_role_access_label("history", false, true),
            Some("ประวัติเท่านั้น")
        );
        assert_eq!(
            WORK_ROLE_NONE_TEXT,
            "No current role and package can open this page. Return to Apps to choose a workspace."
        );
        assert_eq!(
            WORK_ROLE_CHANGED_TEXT,
            "Your access or selected role changed. Review the current choices and choose again."
        );
    }
}

#[cfg(test)]
mod record_drawer_tests {
    use super::*;

    #[test]
    fn record_sections_cover_the_three_record_kinds() {
        assert_eq!(record_sections("asset"), vec!["overview"]);
        assert_eq!(record_sections("maintenance"), vec!["overview"]);
        assert_eq!(record_sections("maintenance_plan"), vec!["overview"]);
        assert!(record_sections("customer").is_empty());
        assert!(record_sections("").is_empty());
        assert!(record_sections("Asset").is_empty());
    }

    #[test]
    fn record_section_defaults_to_overview_and_rejects_unknown() {
        for kind in ["asset", "maintenance", "maintenance_plan"] {
            assert_eq!(record_section(kind, None), Some("overview"));
            assert_eq!(record_section(kind, Some("")), Some("overview"));
            assert_eq!(record_section(kind, Some("  ")), Some("overview"));
            assert_eq!(record_section(kind, Some("overview")), Some("overview"));
            assert_eq!(record_section(kind, Some(" overview ")), Some("overview"));
            assert_eq!(record_section(kind, Some("history")), None);
            assert_eq!(record_section(kind, Some("Overview")), None);
            assert_eq!(record_section(kind, Some("details")), None);
        }
        assert_eq!(record_section("unknown", None), None);
        assert_eq!(record_section("unknown", Some("overview")), None);
    }

    #[test]
    fn record_id_ok_rejects_blank_ids() {
        assert!(record_id_ok("ast-1"));
        assert!(record_id_ok(" ast-1 "));
        assert!(!record_id_ok(""));
        assert!(!record_id_ok("   "));
    }

    #[test]
    fn record_unavailable_covers_forbidden_and_not_found_only() {
        assert!(record_unavailable(&AssetsError::Forbidden));
        assert!(record_unavailable(&AssetsError::NotFound));
        assert!(!record_unavailable(&AssetsError::Unauthorized));
        assert!(!record_unavailable(&AssetsError::Conflict("x".to_owned())));
        assert!(!record_unavailable(&AssetsError::Unavailable("x".to_owned())));
        assert!(!record_unavailable(&AssetsError::Invalid("x".to_owned())));
    }

    #[test]
    fn record_unavailable_text_matches_legacy_scope_alert() {
        assert_eq!(
            RECORD_UNAVAILABLE_TEXT,
            "This record is unavailable in your current work scope."
        );
    }
}

#[cfg(test)]
mod drawer_dirty_guard_tests {
    use super::*;

    #[test]
    fn custody_edits_are_dirty_until_reverted_or_held() {
        assert!(!assign_dirty("", "", "", false));
        assert!(!assign_dirty("  ", " ", " ", false));
        assert!(assign_dirty("Bay 2", "", "", false));
        assert!(assign_dirty("", "u1", "", false));
        assert!(assign_dirty("", "", "moved", false));
        assert!(assign_dirty("", "", "", true));
        assert!(!condition_dirty("good", "good", "", false));
        assert!(condition_dirty("unsafe", "good", "", false));
        assert!(condition_dirty("good", "good", "seen", false));
        assert!(condition_dirty("good", "good", "", true));
        assert!(!link_dirty("", "", false));
        assert!(link_dirty("fin-1", "", false));
        assert!(link_dirty("", "why", false));
        assert!(!reason_dirty("", false));
        assert!(reason_dirty("why", false));
        assert!(reason_dirty("", true));
    }

    #[test]
    fn docs_edits_are_dirty_until_reverted_or_held() {
        assert!(!docs_dirty("photo", "photo", "", "", false, false));
        assert!(docs_dirty("invoice", "photo", "", "", false, false));
        assert!(docs_dirty("photo", "photo", "caption", "", false, false));
        assert!(docs_dirty("photo", "photo", "", "why", false, false));
        assert!(docs_dirty("photo", "photo", "", "", true, false));
        assert!(docs_dirty("photo", "photo", "", "", false, true));
    }

    #[test]
    fn guard_close_confirms_only_when_dirty_and_keeps_target() {
        assert_eq!(guard_close(false, None), None);
        assert_eq!(guard_close(false, Some("a2".to_owned())), None);
        assert_eq!(guard_close(true, None), Some(None));
        assert_eq!(
            guard_close(true, Some("a2".to_owned())),
            Some(Some("a2".to_owned()))
        );
    }

    #[test]
    fn active_pick_close_is_noop_and_keeps_dirty_state() {
        let picked = Some("a1".to_owned());
        assert!(same_pick(&picked, &Some("a1".to_owned())));
        assert!(!discard_clears(&picked, &Some("a1".to_owned())));
        assert!(!same_pick(&picked, &Some("a2".to_owned())));
        assert!(discard_clears(&picked, &Some("a2".to_owned())));
        assert!(discard_clears(&picked, &None));
        assert!(!same_pick(&None, &Some("a1".to_owned())));
        assert!(same_pick(&None, &None));
    }

    #[test]
    fn work_edits_are_dirty_until_reverted_or_held() {
        let lots = HashMap::new();
        assert!(!work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "start", "schedule", "", "", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "u1", "", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "2026-01-01", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "unsafe", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "done", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "w1", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "2", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "2026-01-01", &lots, "", false
        ));
        let mut lots = HashMap::new();
        lots.insert("lot1".to_owned(), "1".to_owned());
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "", false
        ));
        let lots = HashMap::new();
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "why", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "", true
        ));
        assert!(!work_dirty(
            "schedule", "schedule", " ", " ", "good", " ", " ", " ", " ", &lots, " ", false
        ));
    }

    #[test]
    fn dirty_pick_survives_filter_hiding_only_when_detail_confirms() {
        let row = Row {
            id: "a1".to_owned(),
            title: "Pump".to_owned(),
            sub: "pump".to_owned(),
            amount: String::new(),
        };
        let picked = Some("a1".to_owned());
        let shown = vec![row.clone()];
        let hidden: Vec<Row> = Vec::new();
        assert_eq!(kept_drawer_pick(&picked, &shown, true, false, false), picked);
        assert_eq!(kept_drawer_pick(&picked, &hidden, true, true, true), picked);
        assert_eq!(kept_drawer_pick(&picked, &hidden, true, true, false), None);
        assert_eq!(kept_drawer_pick(&picked, &hidden, true, false, true), None);
        assert_eq!(kept_drawer_pick(&picked, &hidden, false, false, false), picked);
        assert_eq!(kept_drawer_pick(&None, &hidden, true, true, true), None);
    }

    #[test]
    fn drawer_dirty_aggregates_panels_and_clears_for_denied_scope() {
        let mut panels = BTreeMap::new();
        assert!(!drawer_dirty(&panels));
        panels.insert("assign".to_owned(), true);
        panels.insert("docs".to_owned(), false);
        assert!(drawer_dirty(&panels));
        panels.insert("assign".to_owned(), false);
        assert!(!drawer_dirty(&panels));
        panels.insert("docs".to_owned(), true);
        assert!(drawer_dirty(&panels));
        panels.clear();
        assert!(!drawer_dirty(&panels));
    }
}

#[cfg(test)]
mod home_recovery_tests {
    use super::*;

    #[test]
    fn home_work_retry_visible_only_after_failed_read() {
        assert!(!home_work_retry_visible(&None));
        assert!(!home_work_retry_visible(&Some(Ok(WorkPage {
            items: Vec::new(),
        }))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Unavailable(
            "down".to_owned()
        )))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Forbidden))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Unauthorized))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Conflict(
            "x".to_owned()
        )))));
        assert!(!home_work_retry_visible(&Some(Err(AssetsError::Invalid(
            "x".to_owned()
        )))));
        assert!(!home_work_retry_visible(&Some(Err(AssetsError::NotFound))));
    }
}

#[cfg(test)]
mod home_entry_gate_tests {
    use super::*;

    fn workspace() -> AssetWorkspaceView {
        AssetWorkspaceView {
            items: Vec::new(),
            can_create: false,
            can_link_finance: false,
            nodes: Vec::new(),
            finance_options: Vec::new(),
        }
    }

    #[test]
    fn home_entry_opens_only_when_workspace_read_succeeds() {
        let assets = Some(Ok(AssetPage { items: Vec::new() }));
        let work = Some(Ok(WorkPage { items: Vec::new() }));
        let ready = Some(Ok(workspace()));
        assert_eq!(home_entry_block(assets.as_ref(), work.as_ref(), ready.as_ref()), None);
        assert_eq!(home_entry_block(None, None, None), None);
        let assets_down = Some(Err(AssetsError::Unavailable("down".to_owned())));
        assert_eq!(
            home_entry_block(assets_down.as_ref(), work.as_ref(), ready.as_ref()),
            None
        );
    }

    #[test]
    fn home_entry_denies_signed_out_even_when_lists_succeed() {
        let assets = Some(Ok(AssetPage { items: Vec::new() }));
        let work = Some(Ok(WorkPage { items: Vec::new() }));
        let signed_out = Some(Err(AssetsError::Unauthorized));
        assert_eq!(
            home_entry_block(assets.as_ref(), work.as_ref(), signed_out.as_ref()),
            Some(AssetsError::Unauthorized)
        );
        let signed_out_assets = Some(Err(AssetsError::Unauthorized));
        let ready = Some(Ok(workspace()));
        assert_eq!(
            home_entry_block(signed_out_assets.as_ref(), work.as_ref(), ready.as_ref()),
            Some(AssetsError::Unauthorized)
        );
        assert_eq!(
            home_entry_block(assets.as_ref(), Some(&Err(AssetsError::Forbidden)), ready.as_ref()),
            Some(AssetsError::Forbidden)
        );
    }

    #[test]
    fn home_entry_failure_blocks_instead_of_opening_workspace() {
        let assets = Some(Ok(AssetPage { items: Vec::new() }));
        let work = Some(Ok(WorkPage { items: Vec::new() }));
        let down = Some(Err(AssetsError::Unavailable("down".to_owned())));
        assert_eq!(
            home_entry_block(assets.as_ref(), work.as_ref(), down.as_ref()),
            Some(AssetsError::Unavailable("down".to_owned()))
        );
        let signed_out = Some(Err(AssetsError::Unauthorized));
        assert_eq!(
            home_entry_block(signed_out.as_ref(), work.as_ref(), down.as_ref()),
            Some(AssetsError::Unauthorized)
        );
    }
}

#[cfg(test)]
mod plan_record_overlay_tests {
    use super::*;

    fn pick(id: Option<&str>) -> Option<String> {
        id.map(str::to_owned)
    }

    #[test]
    fn plan_record_overlay_shows_only_open_current_pick() {
        assert_eq!(
            plan_overlay_id(&pick(Some("p1")), &pick(Some("p1"))),
            pick(Some("p1"))
        );
        assert_eq!(plan_overlay_id(&pick(Some("p1")), &pick(None)), None);
        assert_eq!(plan_overlay_id(&pick(Some("p1")), &pick(Some("p2"))), None);
        assert_eq!(plan_overlay_id(&pick(None), &pick(Some("p1"))), None);
        assert_eq!(plan_overlay_id(&pick(None), &pick(None)), None);
    }

    #[test]
    fn plan_record_overlay_close_restores_prior_selection() {
        assert_eq!(
            plan_focus_after_close(&pick(Some("p1")), &pick(Some("p1"))),
            pick(Some("p1"))
        );
        assert_eq!(
            plan_focus_after_close(&pick(Some("p1")), &pick(None)),
            pick(Some("p1"))
        );
        assert_eq!(
            plan_focus_after_close(&pick(Some("p1")), &pick(Some("p2"))),
            pick(Some("p1"))
        );
        assert_eq!(plan_focus_after_close(&pick(None), &pick(Some("p1"))), None);
        assert_eq!(plan_focus_after_close(&pick(None), &pick(None)), None);
    }

    #[test]
    fn plan_record_overlay_row_focus_script_targets_row() {
        assert_eq!(plan_row_dom_id("p1"), "ast-plan-row-p1");
        assert_eq!(
            plan_focus_script("p1"),
            "document.getElementById(\"ast-plan-row-p1\")?.focus();"
        );
        assert_eq!(
            plan_focus_script("a\"b"),
            "document.getElementById(\"ast-plan-row-a\\\"b\")?.focus();"
        );
    }

    #[test]
    fn plan_record_overlay_css_covers_reduced_motion() {
        assert!(PLAN_OVERLAY_CSS.contains("@media (prefers-reduced-motion:reduce)"));
        assert!(PLAN_OVERLAY_CSS.contains("transition:none!important"));
        assert!(PLAN_OVERLAY_CSS.contains("animation:none!important"));
        assert!(PLAN_OVERLAY_CSS.contains(".ast-plan-overlay"));
        assert!(PLAN_OVERLAY_CSS.contains("position:fixed"));
    }
}

#[allow(non_snake_case)]
pub fn AssetsStandalone(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    rsx! {
        div {
            { AssetsHome(port.clone(), holding_slug.clone()) }
            { AssetList(port.clone(), holding_slug.clone()) }
            { WorkList(port.clone(), holding_slug.clone()) }
            { PlanList(port.clone(), holding_slug.clone()) }
            { FinancialList(port.clone(), holding_slug.clone()) }
        }
    }
}

#[cfg(test)]
mod downtime_screen_tests {
    use super::*;

    fn evidence(id: &str, started_at: i64, ended_at: i64) -> DowntimeEvidence {
        DowntimeEvidence {
            id: id.to_owned(),
            version: "3".to_owned(),
            status: "completed".to_owned(),
            title: "Fix pump".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            started_at,
            ended_at,
        }
    }

    #[test]
    fn downtime_input_error_cases() {
        assert_eq!(
            downtime_input_error("2026-01-01T00:00", "2026-04-01T00:00", "pump"),
            None
        );
        assert_eq!(
            downtime_input_error("", "2026-04-01T00:00", ""),
            Some("Enter a valid start date and time in UTC.")
        );
        assert_eq!(
            downtime_input_error("2026-01-01T00:00", "not-a-date", ""),
            Some("Enter a valid end date and time in UTC.")
        );
        assert_eq!(
            downtime_input_error("2026-04-01T00:00", "2026-01-01T00:00", ""),
            Some("Choose an end after the start.")
        );
        assert_eq!(
            downtime_input_error("2026-01-01T00:00", "2026-04-01T00:00", &"x".repeat(201)),
            Some("Search text must be 200 characters or fewer.")
        );
    }

    #[test]
    fn downtime_duration_cases() {
        assert_eq!(downtime_duration(0, 45_000), "45s");
        assert_eq!(downtime_duration(0, 5 * 60_000), "5m");
        assert_eq!(downtime_duration(0, 90 * 60_000), "1h 30m");
        assert_eq!(downtime_duration(0, 26 * 3_600_000), "1d 2h");
        assert_eq!(downtime_duration(5000, 1000), "0s");
    }

    #[test]
    fn downtime_row_and_next_cursor() {
        let first = evidence("w2", 0, 90 * 60_000);
        let last = evidence("w1", 0, 45_000);
        let row = downtime_row(&first);
        assert_eq!(row.id, "w2");
        assert_eq!(row.title, "Fix pump");
        assert_eq!(row.sub, "AST-1 · Pump · completed");
        assert_eq!(row.amount, "1h 30m");
        assert_eq!(
            downtime_next_cursor(&[first, last]),
            Some((45_000, "w1".to_owned()))
        );
        assert_eq!(downtime_next_cursor(&[]), None);
    }

    #[test]
    fn downtime_default_from_windows() {
        assert_eq!(downtime_default_from(DOWNTIME_WINDOW_MS + 1000), 1000);
        assert_eq!(downtime_default_from(1000), 0);
    }
}

#[cfg(test)]
mod register_filter_tests {
    use super::*;

    fn asset(id: &str, category: &str, state: &str, custodian: &str) -> Asset {
        Asset {
            id: id.to_owned(),
            code: format!("AST-{id}"),
            name: format!("Pump {id}"),
            category: category.to_owned(),
            cost_minor: 1000,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: state.to_owned(),
            placement: "Bay 2".to_owned(),
            custodian: custodian.to_owned(),
        }
    }

    fn page() -> AssetPage {
        AssetPage {
            items: vec![
                asset("1", "pump", "in_service", "Nok"),
                asset("2", "pump", "registered", ""),
                asset("3", "motor", "in_service", "Ari"),
                asset("4", " motor ", "retired", ""),
                asset("5", "", "retired", "Nok"),
            ],
        }
    }

    #[test]
    fn asset_matches_searches_real_fields_case_insensitively() {
        let items = page().items;
        let first = &items[0];
        assert!(asset_matches(first, "", "", ""));
        assert!(asset_matches(first, "ast-1", "", ""));
        assert!(asset_matches(first, "PUMP 1", "", ""));
        assert!(!asset_matches(first, "nok", "", ""));
        assert!(!asset_matches(first, "bay", "", ""));
        assert!(!asset_matches(first, "good", "", ""));
        assert!(asset_matches(first, "in_service", "", ""));
        assert!(!asset_matches(first, "motor", "", ""));
        assert!(!asset_matches(first, "  ", "pump", "retired"));
    }

    #[test]
    fn asset_matches_category_and_status_are_exact_after_trim() {
        let items = page().items;
        assert!(asset_matches(&items[0], "", "pump", "in_service"));
        assert!(!asset_matches(&items[0], "", "pum", "in_service"));
        assert!(!asset_matches(&items[0], "", "pump", "In_Service"));
        assert!(asset_matches(&items[3], "", "motor", "retired"));
    }

    #[test]
    fn register_assets_composes_custody_with_text_filters() {
        let source = page();
        let ids = |found: Vec<&Asset>| {
            found
                .iter()
                .map(|asset| asset.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(register_assets(&source, Custody::Named, "in_service", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert!(register_assets(&source, Custody::Named, "nok", "", "").is_empty());
        assert!(register_assets(&source, Custody::Named, "bay", "", "").is_empty());
        assert_eq!(
            ids(register_assets(
                &source,
                Custody::All,
                "",
                "pump",
                "in_service"
            )),
            vec!["1".to_owned()]
        );
        assert!(register_assets(&source, Custody::Unnamed, "ari", "", "").is_empty());
    }

    #[test]
    fn register_options_are_distinct_trimmed_and_skip_empty() {
        assert_eq!(register_categories(&page()), vec!["pump", "motor"]);
        assert_eq!(
            register_statuses(&page()),
            vec!["in_service", "registered", "retired"]
        );
        let empty = AssetPage { items: Vec::new() };
        assert!(register_categories(&empty).is_empty());
        assert!(register_statuses(&empty).is_empty());
    }

    #[test]
    fn asset_page_rows_filtered_pages_after_filtering() {
        let rows = asset_page_rows_filtered(&page(), Custody::All, "", "pump", "", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1");
        let rows = asset_page_rows_filtered(&page(), Custody::All, "", "pump", "", 25);
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["1", "2"]
        );
        assert!(asset_page_rows_filtered(&page(), Custody::All, "zzz", "", "", 25).is_empty());
    }

    #[test]
    fn filtered_empty_keeps_register_facets() {
        let source = page();
        assert!(register_assets(&source, Custody::All, "zzz", "", "").is_empty());
        assert_eq!(source.items.len(), 5);
        assert_eq!(register_categories(&source), vec!["pump", "motor"]);
        assert_eq!(
            register_statuses(&source),
            vec!["in_service", "registered", "retired"]
        );
        assert_eq!(custody_counts(&source), (3, 2));
        assert!(register_assets(&source, Custody::Named, "", "pump", "retired").is_empty());
        assert_eq!(register_categories(&source), vec!["pump", "motor"]);
    }

    #[test]
    fn overlong_term_filters_locally_without_failing() {
        let source = page();
        let long = "x".repeat(201);
        assert!(!asset_matches(&source.items[0], &long, "", ""));
        assert!(register_assets(&source, Custody::All, &long, "", "").is_empty());
        assert_eq!(register_categories(&source), vec!["pump", "motor"]);
        assert_eq!(source.items.len(), 5);
    }

    fn filter_query(term: &str, category: &str, status: &str) -> crate::port::AssetQuery {
        crate::port::AssetQuery {
            term: term.to_owned(),
            category: category.to_owned(),
            status: status.to_owned(),
            unit: String::new(),
        }
    }

    #[test]
    fn register_href_filtered_retains_filters_through_selection() {
        let href = register_href_filtered(
            "acme",
            Some("a1"),
            &filter_query(" pump x ", "motor", "in_service"),
            "dept-1",
        );
        assert_eq!(
            href.as_deref(),
            Some("/holdings/acme/services/assets/register/a1?q=pump+x&category=motor&status=in_service&unit=dept-1")
        );
        let raw = href.unwrap();
        let query = raw.split('?').nth(1).unwrap_or("");
        let (back, unit) = register_filter_from_query(query);
        assert_eq!(
            back,
            crate::port::AssetQuery {
                term: "pump x".to_owned(),
                category: "motor".to_owned(),
                status: "in_service".to_owned(),
                unit: "dept-1".to_owned(),
            }
        );
        assert_eq!(unit, "dept-1");
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", "", ""), "  "),
            register_href("acme", None)
        );
        assert_eq!(
            register_href_filtered("acme", Some("a1"), &filter_query("", "", ""), ""),
            register_href("acme", Some("a1"))
        );
    }

    #[test]
    fn register_href_filtered_rejects_overlong_parts() {
        let long = "x".repeat(201);
        assert_eq!(
            register_href_filtered("acme", None, &filter_query(&long, "", ""), ""),
            None
        );
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", &long, ""), ""),
            None
        );
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", "", &long), ""),
            None
        );
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", "", ""), &long),
            None
        );
        assert_eq!(
            register_href_filtered("a/b", None, &filter_query("pump", "", ""), ""),
            None
        );
    }

    #[test]
    fn register_href_filtered_rejects_unrepresentable_parts() {
        for bad in ["50%", "a\\b", "a//b", "a\tb"] {
            assert_eq!(
                register_href_filtered("acme", None, &filter_query(bad, "", ""), ""),
                None
            );
            assert_eq!(
                register_href_filtered("acme", None, &filter_query("", bad, ""), ""),
                None
            );
            assert_eq!(
                register_href_filtered("acme", None, &filter_query("", "", bad), ""),
                None
            );
            assert_eq!(
                register_href_filtered("acme", None, &filter_query("", "", ""), bad),
                None
            );
        }
        let href = register_href_filtered("acme", None, &filter_query("a+b c", "", ""), "");
        assert_eq!(
            href.as_deref(),
            Some("/holdings/acme/services/assets/register?q=a%2Bb+c")
        );
        let (back, _) = register_filter_from_query(href.unwrap().split('?').nth(1).unwrap_or(""));
        assert_eq!(back, filter_query("a+b c", "", ""));
    }

    #[test]
    fn register_filter_from_query_first_value_wins_and_decodes() {
        let (query, unit) =
            register_filter_from_query("?q=a+b%20c&category=motor&category=pump&bogus=1&unit=%ZZ#x");
        assert_eq!(
            query,
            crate::port::AssetQuery {
                term: "a b c".to_owned(),
                category: "motor".to_owned(),
                status: String::new(),
                unit: "%ZZ".to_owned(),
            }
        );
        assert_eq!(unit, "%ZZ");
        let (query, unit) =
            register_filter_from_query("%71=pump&cat%65gory=motor&%73tatus=in_service&unit=dept-1");
        assert_eq!(
            query,
            crate::port::AssetQuery {
                term: "pump".to_owned(),
                category: "motor".to_owned(),
                status: "in_service".to_owned(),
                unit: "dept-1".to_owned(),
            }
        );
        assert_eq!(unit, "dept-1");
        let (query, unit) = register_filter_from_query("");
        assert_eq!(query, filter_query("", "", ""));
        assert_eq!(unit, "");
    }

    #[test]
    fn register_unit_known_matches_workspace_node_authority() {
        let node = |id: &str, kind: &str| NodeOption {
            id: id.to_owned(),
            kind: kind.to_owned(),
            display_name: id.to_owned(),
            branch_id: None,
        };
        let nodes = vec![
            node("hq", "headquarters"),
            node("b1", "branch"),
            node("d1", "department"),
            node("p1", "person"),
        ];
        assert!(register_unit_known("", &nodes));
        assert!(register_unit_known(" b1 ", &nodes));
        assert!(register_unit_known("d1", &nodes));
        assert!(register_unit_known("hq", &nodes));
        assert!(!register_unit_known("p1", &nodes));
        assert!(!register_unit_known("nope", &nodes));
    }

    #[test]
    fn register_initial_query_carries_unit_to_server_query() {
        let (parsed, unit) =
            register_filter_from_query("q=pump&category=motor&status=in_service&unit=dept-1");
        assert_eq!(parsed.unit, "dept-1");
        let query = register_server_query(&parsed.term, &parsed.category, &parsed.status, &unit);
        assert_eq!(query.unit, "dept-1");
        assert_eq!(
            query.suffix().expect("suffix"),
            "/assets?search=pump&category=motor&status=in_service&unit=dept-1"
        );
        let padded = register_server_query("", "", "", " dept-1 ");
        assert_eq!(padded.unit, "dept-1");
    }

    #[test]
    fn register_workspace_facets_ignore_filtered_page() {
        let items = page().items;
        let view = AssetWorkspaceView {
            items: items.clone(),
            can_create: false,
            can_link_finance: false,
            nodes: Vec::new(),
            finance_options: Vec::new(),
        };
        let filtered = AssetPage {
            items: vec![items[0].clone()],
        };
        assert_eq!(register_categories(&filtered), vec!["pump"]);
        assert_eq!(register_workspace_categories(&view), vec!["pump", "motor"]);
        assert_eq!(
            register_workspace_statuses(&view),
            vec!["in_service", "registered", "retired"]
        );
    }

    #[test]
    fn register_facet_union_keeps_page_values_beyond_workspace() {
        let workspace = vec!["pump".to_owned()];
        let page = vec!["motor".to_owned(), "pump".to_owned()];
        assert_eq!(
            register_facet_union(&workspace, &page),
            vec!["pump".to_owned(), "motor".to_owned()]
        );
        assert_eq!(
            register_facet_union(&[], &page),
            vec!["motor".to_owned(), "pump".to_owned()]
        );
    }

    #[test]
    fn register_unit_options_keep_org_kinds_in_order_and_skip_dupes() {
        let node = |id: &str, kind: &str, name: &str| NodeOption {
            id: id.to_owned(),
            kind: kind.to_owned(),
            display_name: name.to_owned(),
            branch_id: None,
        };
        let nodes = vec![
            node("hq", "headquarters", "Headquarters"),
            node("b1", "branch", "Branch One"),
            node("d1", "department", ""),
            node("p1", "person", "Person One"),
            node("b1", "branch", "Branch Duplicate"),
            node("  ", "branch", "Blank"),
        ];
        let options = register_unit_options(&nodes);
        assert_eq!(
            options.iter().map(|node| node.id.as_str()).collect::<Vec<_>>(),
            vec!["hq", "b1", "d1"]
        );
        assert_eq!(register_unit_label(&options[0]), "Headquarters");
        assert_eq!(register_unit_label(&options[2]), "d1");
    }

    #[test]
    fn register_cleared_query_drops_all_parts_including_unit() {
        let cleared = register_cleared_query();
        assert_eq!(cleared, crate::port::AssetQuery::default());
        assert_eq!(cleared.suffix().expect("suffix"), "/assets");
    }
}

#[cfg(test)]
mod list_discovery_tests {
    use super::*;

    fn work(id: &str, title: &str, state: &str, priority: &str, owner: &str) -> Work {
        Work {
            id: id.to_owned(),
            title: title.to_owned(),
            asset_code: format!("AST-{id}"),
            asset_name: format!("Asset {id}"),
            priority: priority.to_owned(),
            state: state.to_owned(),
            owner: owner.to_owned(),
            scheduled_at: None,
        }
    }

    fn plan(id: &str, title: &str, state: &str, priority: &str) -> Plan {
        Plan {
            id: id.to_owned(),
            title: title.to_owned(),
            asset_id: format!("ast-{id}"),
            asset_code: format!("AST-{id}"),
            asset_name: format!("Asset {id}"),
            priority: priority.to_owned(),
            owner: "Sam".to_owned(),
            owner_id: "u2".to_owned(),
            interval_days: 7,
            time_zone: "Asia/Bangkok".to_owned(),
            first_due_local: "2026-01-05T09:00".to_owned(),
            next_due_local: "2026-01-05T09:00".to_owned(),
            next_due_at: 1_767_229_200_000,
            lead_days: 7,
            state: state.to_owned(),
            version: 1,
            created_by: "u9".to_owned(),
            edited_by: "u9".to_owned(),
            owner_eligible: false,
        }
    }

    fn financial(id: &str, number: &str, status: &str) -> FinancialAsset {
        FinancialAsset {
            id: id.to_owned(),
            asset_number: number.to_owned(),
            name: format!("Finance {id}"),
            status: status.to_owned(),
            version: 1,
            currency: "THB".to_owned(),
            cost_minor: 1000,
            book_value_minor: 900,
        }
    }

    fn financial_page(items: Vec<FinancialAsset>) -> FinancialPage {
        FinancialPage {
            available: true,
            context_key: None,
            unavailable_reason: None,
            can_create: true,
            can_read_physical_register: false,
            can_register_physical: false,
            items,
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: true,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    #[test]
    fn work_matches_search_and_exact_filters() {
        let page = WorkPage {
            items: vec![
                work("1", "Fix pump", "open", "high", "Nok"),
                work("2", "Inspect motor", "in_progress", "normal", "Ari"),
                work("3", "Fix pump housing", "open", "normal", "Nok"),
            ],
        };
        let ids = |found: Vec<&Work>| {
            found
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(matching_work(&page, "PUMP", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert_eq!(
            ids(matching_work(&page, "", "open", "normal")),
            vec!["3".to_owned()]
        );
        assert_eq!(
            ids(matching_work(&page, "nok", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert!(matching_work(&page, "", "ope", "").is_empty());
        assert_eq!(work_states(&page), vec!["open", "in_progress"]);
        assert_eq!(work_priorities(&page), vec!["high", "normal"]);
        let rows = work_page_rows_filtered(&page, "pump", "", "", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1");
        assert_eq!(work_page_rows_filtered(&page, "pump", "", "", 25).len(), 2);
    }

    #[test]
    fn holding_slug_ok_accepts_selected_holdings_only() {
        assert!(holding_slug_ok("acme"));
        assert!(holding_slug_ok("acme-1_a"));
        assert!(holding_slug_ok(&"a".repeat(128)));
        assert!(!holding_slug_ok(""));
        assert!(!holding_slug_ok("   "));
        assert!(!holding_slug_ok(" acme "));
        assert!(!holding_slug_ok("ACME"));
        assert!(!holding_slug_ok("a/b"));
        assert!(!holding_slug_ok("a b"));
        assert!(!holding_slug_ok(".."));
        assert!(!holding_slug_ok("acme\u{301}"));
        assert!(!holding_slug_ok(&"a".repeat(129)));
    }

    #[test]
    fn plan_matches_search_and_exact_filters() {
        let page = PlanPage {
            items: vec![
                plan("1", "Weekly inspection", "active", "high"),
                plan("2", "Monthly pump check", "draft", "normal"),
                plan("3", "Weekly motor check", "paused", "high"),
            ],
        };
        let ids = |found: Vec<&Plan>| {
            found
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(matching_plans(&page, "weekly", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert_eq!(
            ids(matching_plans(&page, "", "paused", "high")),
            vec!["3".to_owned()]
        );
        assert_eq!(
            ids(matching_plans(&page, "bangkok", "", "")),
            vec!["1".to_owned(), "2".to_owned(), "3".to_owned()]
        );
        assert!(matching_plans(&page, "", "Active", "").is_empty());
        assert_eq!(plan_states(&page), vec!["active", "draft", "paused"]);
        assert_eq!(plan_priorities(&page), vec!["high", "normal"]);
        let rows = plan_page_rows_filtered(&page, "weekly", "", "", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1");
    }

    #[test]
    fn financial_matches_search_status_and_unavailable_guard() {
        let page = financial_page(vec![
            financial("f1", "FA-901", "draft"),
            financial("f2", "FA-902", "in_service"),
            financial("f3", "FA-903", "draft"),
        ]);
        let ids = |found: Vec<&FinancialAsset>| {
            found
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(matching_financial(&page, "fa-90", "")),
            vec!["f1".to_owned(), "f2".to_owned(), "f3".to_owned()]
        );
        assert_eq!(
            ids(matching_financial(&page, "", "draft")),
            vec!["f1".to_owned(), "f3".to_owned()]
        );
        assert!(matching_financial(&page, "", "Draft").is_empty());
        assert_eq!(financial_statuses(&page), vec!["draft", "in_service"]);
        let rows = financial_page_rows_filtered(&page, "", "draft", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "f1");
        assert_eq!(financial_page_rows_filtered(&page, "", "draft", 25).len(), 2);
        let mut closed = financial_page(vec![financial("f1", "FA-901", "draft")]);
        closed.available = false;
        assert!(matching_financial(&closed, "", "").is_empty());
        assert!(financial_statuses(&closed).is_empty());
        assert!(financial_page_rows_filtered(&closed, "", "", 25).is_empty());
    }
}

#[cfg(test)]
mod generated_work_tests {
    use super::*;

    fn occurrence(id: &str, work_id: &str) -> Occurrence {
        Occurrence {
            id: id.to_owned(),
            work_order_id: work_id.to_owned(),
            due_local: "2026-01-05T09:00".to_owned(),
            due_at: 1_767_229_200_000,
            status: "generated".to_owned(),
            work_version: 1,
        }
    }

    fn plan_view(occurrences: Vec<Occurrence>) -> PlanDetailView {
        PlanDetailView {
            plan: Plan {
                id: "plan1".to_owned(),
                title: "Weekly inspection".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "high".to_owned(),
                owner: "Sam".to_owned(),
                owner_id: "u2".to_owned(),
                interval_days: 7,
                time_zone: "Asia/Bangkok".to_owned(),
                first_due_local: "2026-01-05T09:00".to_owned(),
                next_due_local: "2026-01-05T09:00".to_owned(),
                next_due_at: 1_767_229_200_000,
                lead_days: 7,
                state: "active".to_owned(),
                version: 2,
                created_by: "u9".to_owned(),
                edited_by: "u9".to_owned(),
                owner_eligible: true,
            },
            can_write: true,
            can_review: true,
            asset_version: Some(4),
            people: Vec::new(),
            actor_id: "rev9".to_owned(),
            history: Vec::new(),
            occurrences,
        }
    }

    #[test]
    fn generated_occurrences_keep_only_openable_work_in_order() {
        let view = plan_view(vec![
            occurrence("occ1", "w1"),
            occurrence("occ2", ""),
            occurrence("occ3", "  "),
            occurrence("occ4", "w1"),
            occurrence("occ5", " w2 "),
        ]);
        let found = generated_occurrences(&view);
        let ids = found
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<String>>();
        assert_eq!(ids, vec!["occ1".to_owned(), "occ5".to_owned()]);
        let row_ids = found
            .iter()
            .map(|item| occurrence_row(item).id)
            .collect::<Vec<String>>();
        assert_eq!(row_ids, vec!["w1".to_owned(), "w2".to_owned()]);
    }

    #[test]
    fn generated_occurrences_empty_without_generated_work() {
        assert!(generated_occurrences(&plan_view(Vec::new())).is_empty());
        let blank = plan_view(vec![occurrence("occ1", "")]);
        assert!(generated_occurrences(&blank).is_empty());
    }

    #[test]
    fn occurrence_row_names_due_status_and_work() {
        let row = occurrence_row(&occurrence("occ1", " w1 "));
        assert_eq!(row.id, "w1");
        assert_eq!(row.title, "2026-01-05T09:00 · generated");
        assert_eq!(row.sub, "2026-01-01 01:00 UTC · Work w1");
        assert_eq!(row.amount, "w1");
    }
}

#[cfg(test)]
mod asset_maintenance_tests {
    use super::*;
    use crate::port::{WorkDetail, WorkEvent};

    fn reference(id: &str) -> MaintenanceReference {
        MaintenanceReference {
            id: id.to_owned(),
            title: format!("Fix {id}"),
            status: "open".to_owned(),
            priority: "high".to_owned(),
            owner_id: "u2".to_owned(),
            scheduled_at: None,
            version: 1,
        }
    }

    fn asset_view(maintenance: Vec<MaintenanceReference>) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: "ast1".to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 1000,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "in_service".to_owned(),
                placement: "Bay 2".to_owned(),
                custodian: "Nok".to_owned(),
            },
            version: 2,
            custodian_id: "u1".to_owned(),
            can_create: true,
            register_settle_existing: None,
            can_review: false,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: "u1".to_owned(),
            retire_requester: String::new(),
            history: Vec::new(),
            maintenance,
            linked_finance: None,
        }
    }

    fn work_view(state: &str, history: Vec<WorkEvent>) -> WorkDetailView {
        WorkDetailView {
            work: WorkDetail {
                id: "w1".to_owned(),
                title: "Fix pump".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "high".to_owned(),
                state: state.to_owned(),
                owner: "Sam".to_owned(),
                owner_id: "u2".to_owned(),
                scheduled_at: None,
                downtime_started_at: None,
                downtime_ended_at: None,
                version: 3,
                owner_eligible: true,
                can_review: false,
                blocked_reason: String::new(),
                completion_evidence: String::new(),
                resulting_condition: String::new(),
            },
            can_create: true,
            maintenance_settle_existing: None,
            people: Vec::new(),
            assets: Vec::new(),
            actor_id: "u2".to_owned(),
            history,
            stock: Vec::new(),
            lots: Vec::new(),
            consumptions: Vec::new(),
        }
    }

    fn event(action: &str, reason: &str, version: i64) -> WorkEvent {
        WorkEvent {
            action: action.to_owned(),
            actor_id: "u2".to_owned(),
            reason: reason.to_owned(),
            status: action.to_owned(),
            version,
        }
    }

    #[test]
    fn kept_work_pick_retains_resumed_detail_hidden_by_blocked_filter() {
        let mut block = event("block", "Waiting on seal", 2);
        block.status = "blocked".to_owned();
        let mut resume = event("resume", "Seal arrived", 3);
        resume.status = "in_progress".to_owned();
        let resumed = work_view("in_progress", vec![block, resume]);
        let picked = Some("w1".to_owned());
        let hidden: Vec<Row> = Vec::new();
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, Some(&resumed)),
            picked
        );
        let blocked = work_view("blocked", vec![event("block", "Waiting on seal", 3)]);
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, Some(&blocked)),
            None
        );
        let mut still_blocked_reason = resumed.clone();
        still_blocked_reason.work.blocked_reason = "Waiting on seal".to_owned();
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, Some(&still_blocked_reason)),
            None
        );
        let other = Some("w9".to_owned());
        assert_eq!(
            kept_work_drawer_pick(&other, &hidden, true, false, Some(&resumed)),
            None
        );
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, None),
            None
        );
    }

    #[test]
    fn openable_maintenance_keeps_first_openable_work_in_order() {
        let view = asset_view(vec![
            reference("w1"),
            reference(""),
            reference("  "),
            reference("w1"),
            reference(" w2 "),
        ]);
        let found = openable_maintenance(&view);
        let ids = found
            .iter()
            .map(|item| maintenance_work_id(item))
            .collect::<Vec<String>>();
        assert_eq!(ids, vec!["w1".to_owned(), "w2".to_owned()]);
    }

    #[test]
    fn openable_maintenance_empty_without_references() {
        assert!(openable_maintenance(&asset_view(Vec::new())).is_empty());
        assert!(openable_maintenance(&asset_view(vec![reference(" ")])).is_empty());
    }

    #[test]
    fn retirement_review_reads_latest_pending_request_and_history() {
        fn event(id: &str, version: i64, action: &str, actor: &str, reason: &str, at: i64) -> AssetEvent {
            AssetEvent {
                id: id.to_owned(),
                asset_id: "ast1".to_owned(),
                version,
                action: action.to_owned(),
                actor_id: actor.to_owned(),
                reason: reason.to_owned(),
                condition: "good".to_owned(),
                lifecycle_status: "in_service".to_owned(),
                placement: Some("Bay 2".to_owned()),
                custodian_id: Some("u1".to_owned()),
                created_at: at,
            }
        }
        let mut view = asset_view(Vec::new());
        assert!(pending_retirement_request(&view).is_none());
        assert!(retirement_history_rows(&view).is_empty());
        view.asset.state = "retirement_pending".to_owned();
        view.history = vec![
            event("e2", 2, "place", "u9", "Placed in bay", 1767139200000),
            event("e3", 3, "retire-request", "u1", "Surplus to requirement", 1767225600000),
            event("e4", 4, "retire-request", "u1", "Renewed after review", 1767312000000),
        ];
        let pending = pending_retirement_request(&view).expect("pending request");
        assert_eq!(pending.version, 4);
        assert_eq!(pending.actor_id, "u1");
        assert_eq!(pending.reason, "Renewed after review");
        let rows = retirement_history_rows(&view);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].sub.contains("Requested by u1"));
        assert!(rows[0].sub.contains("Surplus to requirement"));
        assert!(!rows[0].amount.is_empty());
        assert!(rows[1].sub.contains("Renewed after review"));
        view.asset.state = "retired".to_owned();
        assert!(pending_retirement_request(&view).is_none());
        assert_eq!(retirement_history_rows(&view).len(), 2);
    }

    #[test]
    fn blocked_reason_text_uses_latest_block_event_only_while_blocked() {
        let blocked = work_view(
            "blocked",
            vec![
                event("start", "Started", 2),
                event("block", "  Waiting on seal  ", 3),
            ],
        );
        assert_eq!(
            blocked_reason_text(&blocked),
            Some("Waiting on seal".to_owned())
        );
        let resumed = work_view(
            "in_progress",
            vec![
                event("block", "Waiting on seal", 3),
                event("resume", "Seal arrived", 4),
            ],
        );
        assert_eq!(blocked_reason_text(&resumed), None);
        let blank = work_view("blocked", vec![event("block", "   ", 3)]);
        assert_eq!(blocked_reason_text(&blank), None);
        let no_history = work_view("blocked", Vec::new());
        assert_eq!(blocked_reason_text(&no_history), None);
    }

    #[test]
    fn completion_outcome_reads_resulting_condition_and_evidence() {
        let mut done = work_view("completed", Vec::new());
        assert_eq!(completion_outcome(&done), None);
        done.work.resulting_condition = "degraded".to_owned();
        done.work.completion_evidence = "  Replaced seal and pressure tested  ".to_owned();
        assert_eq!(
            completion_outcome(&done),
            Some((
                "degraded".to_owned(),
                "Replaced seal and pressure tested".to_owned()
            ))
        );
        done.work.resulting_condition = "  ".to_owned();
        assert_eq!(completion_outcome(&done), None);
    }

    #[test]
    fn linked_asset_status_matches_linked_asset_option_only() {
        let mut view = work_view("completed", Vec::new());
        assert_eq!(linked_asset_status(&view), None);
        view.assets = vec![WorkAssetOption {
            id: "ast2".to_owned(),
            code: "AST-2".to_owned(),
            name: "Valve".to_owned(),
            version: 2,
            condition: "good".to_owned(),
            lifecycle_status: "in_service".to_owned(),
        }];
        assert_eq!(linked_asset_status(&view), None);
        view.assets[0].id = "ast1".to_owned();
        assert_eq!(
            linked_asset_status(&view),
            Some(("good".to_owned(), "in_service".to_owned()))
        );
        view.assets[0].condition = String::new();
        view.assets[0].lifecycle_status = "maintenance".to_owned();
        assert_eq!(
            linked_asset_status(&view),
            Some((String::new(), "maintenance".to_owned()))
        );
    }

    #[test]
    fn downtime_window_shows_started_ended_and_ongoing() {
        let mut view = work_view("completed", Vec::new());
        assert_eq!(downtime_window(&view), None);
        view.work.downtime_started_at = Some(1_735_689_600_000);
        assert_eq!(
            downtime_window(&view),
            Some("2025-01-01 00:00 UTC · ongoing".to_owned())
        );
        view.work.downtime_ended_at = Some(1_735_776_000_000);
        assert_eq!(
            downtime_window(&view),
            Some("2025-01-01 00:00 UTC to 2025-01-02 00:00 UTC".to_owned())
        );
        view.work.downtime_started_at = None;
        assert_eq!(downtime_window(&view), None);
    }

    #[test]
    fn blocked_reason_text_prefers_work_field_over_history() {
        let mut blocked = work_view("blocked", vec![event("block", "History reason", 3)]);
        blocked.work.blocked_reason = "  Field reason  ".to_owned();
        assert_eq!(blocked_reason_text(&blocked), Some("Field reason".to_owned()));
    }

    #[test]
    fn selected_maintenance_history_reads_back_completed_detail_after_stale_open_reference() {
        let mut reference = reference("w1");
        reference.title = "Fix pump".to_owned();
        reference.status = "in_progress".to_owned();
        reference.version = 3;
        let asset = asset_view(vec![reference]);
        let picked = Some("w1".to_owned());
        let mut done_event = event("complete", "Replaced seal", 4);
        done_event.status = "completed".to_owned();
        let mut completed = work_view("completed", vec![done_event]);
        completed.work.version = 4;
        completed.work.resulting_condition = "good".to_owned();
        completed.work.completion_evidence = "Replaced seal and pressure tested".to_owned();
        let got = Ok(Some(completed.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale open reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("completed")
        );
        let no_event = Ok(Some({
            let mut view = completed.clone();
            view.history = vec![event("start", "Started", 2)];
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&no_event)).is_none());
        let wrong_event_version = Ok(Some({
            let mut view = completed.clone();
            view.history[0].version = 3;
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_version)).is_none()
        );
        let blank_evidence = Ok(Some({
            let mut view = completed.clone();
            view.work.completion_evidence = "  ".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_evidence)).is_none());
        let blank_condition = Ok(Some({
            let mut view = completed.clone();
            view.work.resulting_condition = String::new();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_condition)).is_none());
        let drifted_title = Ok(Some({
            let mut view = completed.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none());
        let foreign = Ok(Some({
            let mut view = completed.clone();
            view.work.asset_id = "ast2".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&foreign)).is_none());
        let mut cancel_event = event("cancel", "No longer needed", 4);
        cancel_event.status = "cancelled".to_owned();
        let mut cancelled = work_view("cancelled", vec![cancel_event]);
        cancelled.work.version = 4;
        let got_cancelled = Ok(Some(cancelled));
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got_cancelled))
                .map(|detail| detail.work.state.as_str()),
            Some("cancelled")
        );
        let same_version = Ok(Some({
            let mut view = completed.clone();
            view.work.version = 3;
            view.history[0].version = 3;
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&same_version)).is_none());
    }

    #[test]
    fn selected_maintenance_history_reads_back_blocked_detail_after_stale_open_reference() {
        let mut reference = reference("w1");
        reference.title = "Fix pump".to_owned();
        reference.status = "in_progress".to_owned();
        reference.version = 2;
        let asset = asset_view(vec![reference]);
        let picked = Some("w1".to_owned());
        let mut block_event = event("block", "  Waiting on seal  ", 3);
        block_event.status = "blocked".to_owned();
        let mut blocked = work_view("blocked", vec![event("start", "Started", 2), block_event.clone()]);
        blocked.work.blocked_reason = "Waiting on seal".to_owned();
        let got = Ok(Some(blocked.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale open reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("blocked")
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .and_then(blocked_reason_text),
            Some("Waiting on seal".to_owned())
        );
        let history_only = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = String::new();
            view
        }));
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&history_only))
                .map(|detail| detail.work.state.as_str()),
            Some("blocked")
        );
        let field_diverges = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = "Waiting on valve".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&field_diverges)).is_none());
        let wrong_event_version = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = String::new();
            view.history[1].version = 2;
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&wrong_event_version)).is_none());
        let wrong_event_status = Ok(Some({
            let mut view = blocked.clone();
            view.history[1].status = "in_progress".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&wrong_event_status)).is_none());
        let wrong_event_action = Ok(Some({
            let mut view = blocked.clone();
            view.history[1].action = "start".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&wrong_event_action)).is_none());
        let blank_reason = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = "  ".to_owned();
            view.history[1].reason = "  ".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_reason)).is_none());
        let resumed = Ok(Some({
            let mut view = blocked.clone();
            view.work.state = "in_progress".to_owned();
            view.work.version = 4;
            view.work.blocked_reason = String::new();
            view.history.push(event("resume", "Seal arrived", 4));
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&resumed)).is_none());
        let same_version = Ok(Some({
            let mut view = blocked.clone();
            view.work.version = 2;
            view.history[1].version = 2;
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&same_version)).is_none());
        let drifted_title = Ok(Some({
            let mut view = blocked.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none());
        let drifted_priority = Ok(Some({
            let mut view = blocked.clone();
            view.work.priority = "low".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_priority)).is_none());
        let drifted_owner = Ok(Some({
            let mut view = blocked.clone();
            view.work.owner_id = "u9".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_owner)).is_none());
        let drifted_schedule = Ok(Some({
            let mut view = blocked.clone();
            view.work.scheduled_at = Some(1_735_689_600_000);
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_schedule)).is_none());
        let foreign = Ok(Some({
            let mut view = blocked.clone();
            view.work.asset_id = "ast2".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&foreign)).is_none());
    }

    #[test]
    fn resume_closed_confirms_resumed_fresh_detail_and_refuses_stale_blocked_detail() {
        fn resumed() -> WorkDetailView {
            let mut block = event("block", "Waiting on seal", 3);
            block.status = "blocked".to_owned();
            let mut resume = event("resume", "Seal arrived", 4);
            resume.status = "in_progress".to_owned();
            let mut view = work_view(
                "in_progress",
                vec![event("start", "Started", 2), block, resume],
            );
            view.work.version = 4;
            view
        }
        let request = WorkChangeRequest {
            expected_version: 3,
            reason: "Seal arrived".to_owned(),
            idempotency_key: "resume-key".to_owned(),
        };
        let done = WorkOutcome {
            id: "w1".to_owned(),
            version: 4,
            status: "in_progress".to_owned(),
        };
        assert!(resume_closed(&resumed(), &request, &done));
        let mut blank_reason = resumed();
        blank_reason.work.blocked_reason = "   ".to_owned();
        assert!(resume_closed(&blank_reason, &request, &done));
        let mut stale_blocked = resumed();
        stale_blocked.work.state = "blocked".to_owned();
        stale_blocked.work.blocked_reason = "Waiting on seal".to_owned();
        assert!(!resume_closed(&stale_blocked, &request, &done));
        let mut carrying_reason = resumed();
        carrying_reason.work.blocked_reason = "Waiting on seal".to_owned();
        assert!(!resume_closed(&carrying_reason, &request, &done));
        let mut wrong_block_status = resumed();
        wrong_block_status.history[1].status = "in_progress".to_owned();
        assert!(!resume_closed(&wrong_block_status, &request, &done));
        let mut wrong_block_version = resumed();
        wrong_block_version.history[1].version = 4;
        assert!(!resume_closed(&wrong_block_version, &request, &done));
        let mut wrong_resume_status = resumed();
        wrong_resume_status.history[2].status = "resume".to_owned();
        assert!(!resume_closed(&wrong_resume_status, &request, &done));
        let mut wrong_resume_reason = resumed();
        wrong_resume_reason.history[2].reason = "Other reason".to_owned();
        assert!(!resume_closed(&wrong_resume_reason, &request, &done));
    }

    #[test]
    fn selected_maintenance_history_reads_back_resumed_detail_after_stale_blocked_reference() {
        let mut reference = reference("w1");
        reference.title = "Fix pump".to_owned();
        reference.status = "in_progress".to_owned();
        reference.version = 2;
        let asset = asset_view(vec![reference]);
        let picked = Some("w1".to_owned());
        let mut block_event = event("block", "Waiting on seal", 3);
        block_event.status = "blocked".to_owned();
        let mut resume_event = event("resume", "Seal arrived", 4);
        resume_event.status = "in_progress".to_owned();
        let mut resumed = work_view(
            "in_progress",
            vec![event("start", "Started", 2), block_event, resume_event],
        );
        resumed.work.version = 4;
        let got = Ok(Some(resumed.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale blocked reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("in_progress")
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .and_then(blocked_reason_text),
            None
        );
        assert_eq!(
            retained_block_reason(&resumed),
            Some("Waiting on seal".to_owned())
        );
        let wrong_resume_status = Ok(Some({
            let mut view = resumed.clone();
            view.history[2].status = "resume".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_resume_status)).is_none()
        );
        let carrying_reason = Ok(Some({
            let mut view = resumed.clone();
            view.work.blocked_reason = "Waiting on seal".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&carrying_reason)).is_none()
        );
        let wrong_block_status = Ok(Some({
            let mut view = resumed.clone();
            view.history[1].status = "in_progress".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_block_status)).is_none()
        );
        let wrong_block_version = Ok(Some({
            let mut view = resumed.clone();
            view.history[1].version = 4;
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_block_version)).is_none()
        );
        let drifted_title = Ok(Some({
            let mut view = resumed.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none()
        );
    }

    #[test]
    fn selected_maintenance_history_reads_back_started_detail_after_stale_scheduled_reference() {
        let mut scheduled_reference = reference("w1");
        scheduled_reference.title = "Fix pump".to_owned();
        scheduled_reference.status = "scheduled".to_owned();
        scheduled_reference.version = 2;
        let asset = asset_view(vec![scheduled_reference]);
        let picked = Some("w1".to_owned());
        let mut start_event = event("start", "Started from register", 3);
        start_event.status = "in_progress".to_owned();
        let started = work_view(
            "in_progress",
            vec![event("created", "Opened from register", 1), start_event],
        );
        let got = Ok(Some(started.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale scheduled reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("in_progress")
        );
        let no_event = Ok(Some({
            let mut view = started.clone();
            view.history = vec![event("created", "Opened from register", 1)];
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&no_event)).is_none());
        let wrong_event_version = Ok(Some({
            let mut view = started.clone();
            view.history[1].version = 2;
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_version)).is_none()
        );
        let wrong_event_status = Ok(Some({
            let mut view = started.clone();
            view.history[1].status = "start".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_status)).is_none()
        );
        let wrong_event_action = Ok(Some({
            let mut view = started.clone();
            view.history[1].action = "resume".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_action)).is_none()
        );
        let blank_reason = Ok(Some({
            let mut view = started.clone();
            view.history[1].reason = "  ".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_reason)).is_none());
        let carrying_reason = Ok(Some({
            let mut view = started.clone();
            view.work.blocked_reason = "Waiting on seal".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&carrying_reason)).is_none()
        );
        let drifted_title = Ok(Some({
            let mut view = started.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none()
        );
        let drifted_priority = Ok(Some({
            let mut view = started.clone();
            view.work.priority = "low".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_priority)).is_none()
        );
        let drifted_owner = Ok(Some({
            let mut view = started.clone();
            view.work.owner_id = "u9".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_owner)).is_none()
        );
        let drifted_schedule = Ok(Some({
            let mut view = started.clone();
            view.work.scheduled_at = Some(1_735_689_600_000);
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_schedule)).is_none()
        );
        let foreign = Ok(Some({
            let mut view = started.clone();
            view.work.asset_id = "ast2".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&foreign)).is_none());
        let mut same_version_reference = reference("w1");
        same_version_reference.title = "Fix pump".to_owned();
        same_version_reference.status = "scheduled".to_owned();
        same_version_reference.version = 3;
        let same_version_asset = asset_view(vec![same_version_reference]);
        assert!(
            selected_maintenance_history(&same_version_asset, &picked, Some(&got)).is_none()
        );
        let mut completed_reference = reference("w1");
        completed_reference.title = "Fix pump".to_owned();
        completed_reference.status = "completed".to_owned();
        completed_reference.version = 2;
        let completed_asset = asset_view(vec![completed_reference]);
        assert!(
            selected_maintenance_history(&completed_asset, &picked, Some(&got)).is_none()
        );
    }

    fn evidence(id: &str) -> DowntimeEvidence {
        DowntimeEvidence {
            id: id.to_owned(),
            version: "3".to_owned(),
            status: "completed".to_owned(),
            title: "Fix pump".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            started_at: 1_735_689_600_000,
            ended_at: 1_735_693_200_000,
        }
    }

    #[test]
    fn openable_downtime_keeps_work_ids_in_order_and_skips_blank_rows() {
        assert_eq!(downtime_work_id(&evidence(" w1 ")), "w1");
        let items = vec![evidence("w1"), evidence("  "), evidence("w2")];
        let found = openable_downtime(&items);
        let ids = found
            .iter()
            .map(|item| downtime_work_id(item))
            .collect::<Vec<String>>();
        assert_eq!(ids, vec!["w1".to_owned(), "w2".to_owned()]);
        assert!(openable_downtime(&[evidence(" ")]).is_empty());
    }

    #[test]
    fn downtime_terminal_work_stays_read_only_for_owner_and_stranger() {
        let owner = work_view("completed", Vec::new());
        assert!(work_allowed_actions(&owner.work.state).is_empty());
        assert!(
            work_blocker(&owner)
                .expect("terminal blocker")
                .contains("cannot change further")
        );
        for action in ["schedule", "start", "block", "resume", "complete", "issue-part", "cancel"] {
            assert!(work_action_blocker(&owner, action).is_some(), "{action}");
        }
        let mut stranger = work_view("cancelled", Vec::new());
        stranger.actor_id = "u9".to_owned();
        stranger.work.owner_eligible = false;
        assert!(
            work_blocker(&stranger)
                .expect("owner blocker")
                .contains("current owner or an eligible reviewer")
        );
    }
}

#[cfg(test)]
mod doc_screen_tests {
    use super::*;

    fn link(id: &str, link_state: &str, source: Option<&str>) -> DocLink {
        DocLink {
            id: id.to_owned(),
            source_id: Some("src".to_owned()),
            filename: format!("{id}.pdf"),
            media: "application/pdf".to_owned(),
            bytes: Some(10),
            source_state: source.map(str::to_owned),
            link_state: link_state.to_owned(),
            caption: None,
            preview: false,
            created_at: 1,
            expires_at: 2,
            bound_at: None,
        }
    }

    fn set(id: &str, version: i64, state: &str, required: i64, links: Vec<DocLink>) -> DocSet {
        DocSet {
            id: id.to_owned(),
            target_type: "asset".to_owned(),
            target_id: "ast1".to_owned(),
            component_ref: None,
            purpose: "manual".to_owned(),
            version,
            required,
            max_files: 2,
            state: state.to_owned(),
            links,
        }
    }

    #[test]
    fn doc_current_prefers_draft_at_version_then_history() {
        let sets = vec![
            set("old", 2, "bound", 0, vec![link("l0", "bound", Some("available"))]),
            set("new", 3, "draft", 0, vec![link("l1", "draft", Some("available"))]),
            set("cur", 4, "bound", 0, vec![link("l2", "bound", Some("available"))]),
        ];
        assert_eq!(doc_current(&sets, 3).expect("draft").id, "new");
        assert_eq!(doc_current(&sets, 4).expect("bound").id, "cur");
        assert!(doc_current(&sets, 9).is_none());
        let history = doc_history(&sets, doc_current(&sets, 4));
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "old");
        assert_eq!(doc_history(&sets, doc_current(&sets, 3)).len(), 2);
    }

    #[test]
    fn doc_bindable_matrix() {
        let ready = set("s", 3, "draft", 0, vec![link("l1", "draft", Some("available"))]);
        assert!(doc_bindable(&ready));
        let scanning = set("s", 3, "draft", 0, vec![link("l1", "draft", Some("scanning"))]);
        assert!(!doc_bindable(&scanning));
        let needed = set("s", 3, "draft", 2, vec![link("l1", "draft", Some("available"))]);
        assert!(!doc_bindable(&needed));
        let bound = set("s", 3, "bound", 0, vec![link("l1", "bound", Some("available"))]);
        assert!(!doc_bindable(&bound));
        let mixed = set(
            "s",
            3,
            "draft",
            0,
            vec![
                link("l1", "draft", Some("available")),
                link("l2", "withdrawn", Some("available")),
            ],
        );
        assert!(doc_bindable(&mixed));
        let empty = set("s", 3, "draft", 0, vec![]);
        assert!(!doc_bindable(&empty));
    }

    #[test]
    fn doc_upload_blocker_matrix() {
        let draft = set("s", 3, "draft", 0, vec![link("l1", "draft", None)]);
        assert!(doc_upload_blocker(false, 3, true, None).expect("deny").contains("cannot add"));
        assert!(doc_upload_blocker(true, 0, true, None).is_some());
        assert!(doc_upload_blocker(true, 3, false, None).expect("no transport").contains("not available"));
        assert!(doc_upload_blocker(true, 3, true, Some(&draft)).is_none());
        let full = set(
            "s",
            3,
            "draft",
            0,
            vec![link("l1", "draft", None), link("l2", "draft", None)],
        );
        assert!(doc_upload_blocker(true, 3, true, Some(&full)).expect("full").contains("maximum"));
        let bound = set("s", 3, "bound", 0, vec![]);
        assert!(doc_upload_blocker(true, 3, true, Some(&bound)).is_some());
    }

    #[test]
    fn doc_intent_identity_binds_bytes_and_caption() {
        let file = DocFile {
            name: "manual.pdf".to_owned(),
            media: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1, 2, 3]),
        };
        let held = DocUp {
            purpose: "manual".to_owned(),
            set_id: None,
            name: file.name.clone(),
            media: file.media.clone(),
            size: 3,
            hash: doc_hash(&file.bytes),
            caption: "Manual".to_owned(),
            create_key: "assets-doc-create-0001".to_owned(),
            reserve_key: "assets-doc-reserve-0001".to_owned(),
        };
        assert!(same_doc_up(&held, "manual", &file, " Manual "));
        assert!(doc_up_error(&held, "manual", &file, "Manual").is_none());
        let other = DocFile {
            bytes: Arc::new(vec![1, 2, 4]),
            ..file.clone()
        };
        assert!(!same_doc_up(&held, "manual", &other, "Manual"));
        assert!(doc_up_error(&held, "warranty", &file, "Manual").is_some());
        let bind = DocBind {
            set_id: "s1".to_owned(),
            version: 3,
            key: "assets-doc-bind-0001".to_owned(),
        };
        assert!(same_doc_bind(&bind, "s1", 3));
        assert!(!same_doc_bind(&bind, "s1", 4));
        let wd = DocWithdraw {
            link_id: "l1".to_owned(),
            reason: "Wrong file".to_owned(),
            key: "assets-doc-withdraw-001".to_owned(),
        };
        assert!(same_doc_withdraw(&wd, "l1", " Wrong file "));
        assert!(!same_doc_withdraw(&wd, "l2", "Wrong file"));
    }

    #[test]
    fn doc_upload_retry_replays_only_the_held_file() {
        let file = DocFile {
            name: "manual.pdf".to_owned(),
            media: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1, 2, 3]),
        };
        let held = DocUp {
            purpose: "manual".to_owned(),
            set_id: None,
            name: file.name.clone(),
            media: file.media.clone(),
            size: 3,
            hash: doc_hash(&file.bytes),
            caption: "Manual".to_owned(),
            create_key: "assets-doc-create-0001".to_owned(),
            reserve_key: "assets-doc-reserve-0001".to_owned(),
        };
        assert!(doc_up_retry_error(&held, "manual", Some(&file), " Manual ").is_none());
        let other = DocFile {
            bytes: Arc::new(vec![1, 2, 4]),
            ..file.clone()
        };
        assert!(doc_up_retry_error(&held, "manual", Some(&other), "Manual").is_some());
        assert!(doc_up_retry_error(&held, "manual", Some(&file), "Edited").is_some());
        assert!(doc_up_retry_error(&held, "warranty", Some(&file), "Manual").is_some());
        assert!(doc_up_retry_error(&held, "manual", None, "Manual").is_some());
    }

    #[test]
    fn doc_link_row_and_state_text() {
        let ready = link("l1", "draft", Some("available"));
        assert_eq!(doc_link_row(&ready).sub, "application/pdf · 10 B · Ready · draft");
        assert_eq!(doc_link_state(&link("l2", "draft", Some("scanning"))), "Scanning");
        assert_eq!(doc_link_state(&link("l3", "draft", Some("malware_rejected"))), "Rejected by scan");
        assert_eq!(doc_link_state(&link("l4", "withdrawn", None)), "withdrawn");
        assert!(!doc_active(&link("l5", "expired", None)));
        assert!(doc_ready(&ready));
    }
}

#[cfg(test)]
mod spare_journal_screen_tests {
    use super::*;
    use crate::port::ConsumptionJournal;

    fn journal_view(can_read_finance: bool, journals: Vec<ConsumptionJournal>) -> WorkJournalView {
        WorkJournalView {
            can_read_finance,
            journals,
        }
    }

    fn journal(consumption_id: &str, journal_id: &str) -> ConsumptionJournal {
        ConsumptionJournal {
            consumption_id: consumption_id.to_owned(),
            journal_id: journal_id.to_owned(),
        }
    }

    #[test]
    fn journal_href_accepts_record_ids_and_rejects_unsafe_text() {
        assert_eq!(
            journal_href("acme", " journal-1 "),
            Some("/holdings/acme/finance/accounting/journals/journal-1".to_owned())
        );
        assert_eq!(
            journal_href("acme", "j_2.5:x"),
            Some("/holdings/acme/finance/accounting/journals/j_2.5:x".to_owned())
        );
        assert_eq!(journal_href("acme", ""), None);
        assert_eq!(journal_href("acme", "   "), None);
        assert_eq!(journal_href("acme", "a/b"), None);
        assert_eq!(journal_href("acme", "a?b"), None);
        assert_eq!(journal_href("acme", "a#b"), None);
        assert_eq!(journal_href("acme", "a b"), None);
        assert_eq!(journal_href("acme", &"x".repeat(181)), None);
        assert_eq!(journal_href("", "journal-1"), None);
        assert_eq!(journal_href("  ", "journal-1"), None);
        assert_eq!(journal_href("a/b", "journal-1"), None);
        assert_eq!(journal_href("a b", "journal-1"), None);
    }

    #[test]
    fn spare_journal_links_gate_on_finance_read_and_skip_invalid_journals() {
        let denied = journal_view(false, vec![journal("c1", "j1")]);
        assert!(spare_journal_links("acme", &denied).is_empty());
        let allowed = journal_view(
            true,
            vec![
                journal("c1", "j1"),
                journal("c2", "  "),
                journal("c3", "bad/id"),
                journal("c4", "j4"),
            ],
        );
        let links = spare_journal_links("acme", &allowed);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].id, "c1");
        assert_eq!(links[0].title, "Review accounting");
        assert_eq!(links[0].sub, "j1");
        assert_eq!(links[0].amount, "/holdings/acme/finance/accounting/journals/j1");
        assert_eq!(links[1].id, "c4");
        assert_eq!(links[1].amount, "/holdings/acme/finance/accounting/journals/j4");
        let empty = journal_view(true, Vec::new());
        assert!(spare_journal_links("acme", &empty).is_empty());
    }
}

#[cfg(test)]
mod support_issue_screen_tests {
    use super::*;

    #[test]
    fn support_issue_href_builds_holding_scoped_path() {
        let path = "/support?sourceKind=asset&sourceId=ast%201&sourceVersion=3";
        assert_eq!(
            support_issue_href("acme", path),
            Some(
                "/holdings/acme/support?sourceKind=asset&sourceId=ast%201&sourceVersion=3"
                    .to_owned()
            )
        );
        assert_eq!(
            support_issue_href(" acme-1_a ", path),
            Some(
                "/holdings/acme-1_a/support?sourceKind=asset&sourceId=ast%201&sourceVersion=3"
                    .to_owned()
            )
        );
    }

    #[test]
    fn support_issue_href_rejects_unsafe_slug_and_path() {
        let path = "/support?sourceKind=asset&sourceId=ast1&sourceVersion=3";
        assert_eq!(support_issue_href("", path), None);
        assert_eq!(support_issue_href("  ", path), None);
        assert_eq!(support_issue_href("a/b", path), None);
        assert_eq!(support_issue_href("a.b", path), None);
        assert_eq!(support_issue_href("a b", path), None);
        assert_eq!(support_issue_href(&"x".repeat(181), path), None);
        assert_eq!(support_issue_href("acme", "/finance/journals/j1"), None);
        assert_eq!(support_issue_href("acme", "/support"), None);
        assert_eq!(support_issue_href("acme", "/support?x=1#frag"), None);
        assert_eq!(support_issue_href("acme", "/support?x=1 2"), None);
        assert_eq!(support_issue_href("acme", "/support?x=\"1\""), None);
    }
}

#[cfg(test)]
mod pick_screen_tests {
    use crate::port::{FinancialDetail, WorkDetail};

    use super::*;

    fn row(id: &str) -> Row {
        Row {
            id: id.to_owned(),
            title: id.to_owned(),
            sub: String::new(),
            amount: String::new(),
        }
    }

    #[test]
    fn kept_pick_drops_pick_outside_visible_rows() {
        let rows = vec![row("1"), row("2")];
        assert_eq!(
            kept_pick(&Some("2".to_owned()), &rows, true),
            Some("2".to_owned())
        );
        assert_eq!(kept_pick(&Some("9".to_owned()), &rows, true), None);
        assert_eq!(kept_pick(&None, &rows, true), None);
        assert_eq!(kept_pick(&Some("9".to_owned()), &[], true), None);
    }

    #[test]
    fn kept_pick_preserves_pick_until_list_ready() {
        assert_eq!(
            kept_pick(&Some("9".to_owned()), &[], false),
            Some("9".to_owned())
        );
        assert_eq!(kept_pick(&None, &[], false), None);
    }

    #[test]
    fn kept_pick_follows_paging_window() {
        let all: Vec<Row> = (0..LIST_PAGE_SIZE + 5)
            .map(|index| row(&index.to_string()))
            .collect();
        let later = (LIST_PAGE_SIZE + 4).to_string();
        let first: Vec<Row> = all.iter().take(shown_count(all.len(), 0)).cloned().collect();
        assert_eq!(kept_pick(&Some(later.clone()), &first, true), None);
        let grown: Vec<Row> = all
            .iter()
            .take(next_shown(all.len(), 0))
            .cloned()
            .collect();
        assert_eq!(
            kept_pick(&Some(later.clone()), &grown, true),
            Some(later)
        );
    }

    fn detail(id: &str) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: id.to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 1000,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "in_service".to_owned(),
                placement: String::new(),
                custodian: String::new(),
            },
            version: 1,
            custodian_id: String::new(),
            can_create: false,
            register_settle_existing: None,
            can_review: false,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: String::new(),
            retire_requester: String::new(),
            history: Vec::new(),
            maintenance: Vec::new(),
            linked_finance: None,
        }
    }

    #[test]
    fn asset_pick_after_detail_clears_denied_scope_and_missing_detail() {
        let picked = Some("1".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(asset_pick_after_detail(&picked, Some(&denied)), None);
        let missing_err = Err(AssetsError::NotFound);
        assert_eq!(asset_pick_after_detail(&picked, Some(&missing_err)), None);
        let missing = Ok(None);
        assert_eq!(asset_pick_after_detail(&picked, Some(&missing)), None);
        assert_eq!(asset_pick_after_detail(&None, Some(&missing)), None);
    }

    #[test]
    fn asset_pick_after_detail_keeps_pick_for_loading_and_retryable_errors() {
        let picked = Some("1".to_owned());
        assert_eq!(asset_pick_after_detail(&picked, None), picked);
        for error in [
            AssetsError::Unauthorized,
            AssetsError::Conflict("x".to_owned()),
            AssetsError::Unavailable("x".to_owned()),
            AssetsError::Invalid("x".to_owned()),
        ] {
            let failed = Err(error);
            assert_eq!(asset_pick_after_detail(&picked, Some(&failed)), picked);
        }
        let ready = Ok(Some(detail("1")));
        assert_eq!(asset_pick_after_detail(&picked, Some(&ready)), picked);
        assert_eq!(asset_pick_after_detail(&None, Some(&ready)), None);
    }

    #[test]
    fn selected_asset_detail_hides_stale_record_after_failed_refresh() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(detail("1")));
        assert!(selected_asset_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_asset_detail(&picked, Some(&denied)).is_none());
        let missing_err = Err(AssetsError::NotFound);
        assert!(selected_asset_detail(&picked, Some(&missing_err)).is_none());
        let missing = Ok(None);
        assert!(selected_asset_detail(&picked, Some(&missing)).is_none());
        assert!(selected_asset_detail(&picked, None).is_none());
        let current = Ok(Some(detail("2")));
        assert_eq!(
            selected_asset_detail(&picked, Some(&current)).map(|view| view.asset.id.as_str()),
            Some("2")
        );
    }

    fn financial_detail(id: &str) -> FinancialDetailView {
        FinancialDetailView {
            detail: FinancialDetail {
                id: id.to_owned(),
                asset_number: "FIN-1".to_owned(),
                name: "Pump".to_owned(),
                status: "in_service".to_owned(),
                version: 1,
                currency: "THB".to_owned(),
                cost_minor: 1000,
                book_value_minor: 1000,
                chart_id: String::new(),
                account_id: String::new(),
                depreciation_account_id: None,
                depreciation_expense_account_id: None,
                residual_minor: 0,
                useful_life_months: 36,
                in_service_date: String::new(),
                accumulated_depreciation_minor: 0,
                activation_journal_id: None,
                can_edit: false,
                can_cancel: false,
                can_recognize: false,
                can_prepare_disposal: false,
            },
            context_key: None,
            can_register_physical: false,
            disposals: Vec::new(),
            events: Vec::new(),
            depreciations: Vec::new(),
            physical_links: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: false,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    fn work_detail(id: &str) -> WorkDetailView {
        WorkDetailView {
            work: WorkDetail {
                id: id.to_owned(),
                title: "Fix pump".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "normal".to_owned(),
                state: "open".to_owned(),
                owner: String::new(),
                owner_id: String::new(),
                scheduled_at: None,
                downtime_started_at: None,
                downtime_ended_at: None,
                version: 1,
                owner_eligible: false,
                can_review: false,
                blocked_reason: String::new(),
                completion_evidence: String::new(),
                resulting_condition: String::new(),
            },
            can_create: false,
            maintenance_settle_existing: None,
            people: Vec::new(),
            assets: Vec::new(),
            actor_id: String::new(),
            history: Vec::new(),
            stock: Vec::new(),
            lots: Vec::new(),
            consumptions: Vec::new(),
        }
    }

    fn plan_detail(id: &str) -> PlanDetailView {
        PlanDetailView {
            plan: Plan {
                id: id.to_owned(),
                title: "Inspect pump".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "normal".to_owned(),
                owner: String::new(),
                owner_id: String::new(),
                interval_days: 30,
                time_zone: "Asia/Bangkok".to_owned(),
                first_due_local: String::new(),
                next_due_local: String::new(),
                next_due_at: 0,
                lead_days: 7,
                state: "active".to_owned(),
                version: 1,
                created_by: String::new(),
                edited_by: String::new(),
                owner_eligible: false,
            },
            can_write: false,
            can_review: false,
            asset_version: None,
            people: Vec::new(),
            actor_id: String::new(),
            history: Vec::new(),
            occurrences: Vec::new(),
        }
    }

    #[test]
    fn selected_financial_detail_hides_stale_record_after_pick_switch() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(financial_detail("1")));
        assert!(selected_financial_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_financial_detail(&picked, Some(&denied)).is_none());
        let missing = Ok(None);
        assert!(selected_financial_detail(&picked, Some(&missing)).is_none());
        assert!(selected_financial_detail(&picked, None).is_none());
        let current = Ok(Some(financial_detail("2")));
        assert_eq!(
            selected_financial_detail(&picked, Some(&current))
                .map(|view| view.detail.id.as_str()),
            Some("2")
        );
    }

    #[test]
    fn financial_pick_after_detail_clears_denied_selection() {
        let picked = Some("2".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(financial_pick_after_detail(&picked, Some(&denied)), None);
        let missing_scope = Err(AssetsError::NotFound);
        assert_eq!(financial_pick_after_detail(&picked, Some(&missing_scope)), None);
        let missing = Ok(None);
        assert_eq!(financial_pick_after_detail(&picked, Some(&missing)), None);
        let sign_in = Err(AssetsError::Unauthorized);
        assert_eq!(
            financial_pick_after_detail(&picked, Some(&sign_in)),
            picked.clone()
        );
        let conflict = Err(AssetsError::Conflict("changed".to_owned()));
        assert_eq!(
            financial_pick_after_detail(&picked, Some(&conflict)),
            picked.clone()
        );
        let current = Ok(Some(financial_detail("2")));
        assert_eq!(
            financial_pick_after_detail(&picked, Some(&current)),
            picked.clone()
        );
        assert_eq!(financial_pick_after_detail(&picked, None), picked);
    }

    #[test]
    fn financial_depreciate_blocker_follows_recognised_basis() {
        let mut view = financial_detail("fa1");
        assert!(financial_action_blocker(&view, "depreciate").is_some());
        view.detail.activation_journal_id = Some("jrn-act-1".to_owned());
        view.detail.depreciation_account_id = Some("acc-dep".to_owned());
        view.detail.depreciation_expense_account_id = Some("acc-exp".to_owned());
        assert_eq!(financial_action_blocker(&view, "depreciate"), None);
        view.disposals.push(FinancialDisposal {
            id: "disp1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 0,
            journal_id: None,
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: false,
            can_cancel: false,
        });
        assert!(financial_action_blocker(&view, "depreciate").is_some());
    }

    #[test]
    fn financial_depreciate_input_intent_and_receipt_match() {
        let view = financial_detail("fa1");
        assert_eq!(
            financial_depreciate_input_error(&view, "per1", "2026-02-15", &BTreeMap::new()),
            None
        );
        assert!(financial_depreciate_input_error(&view, "", "2026-02-15", &BTreeMap::new()).is_some());
        assert!(financial_depreciate_input_error(&view, "per1", "2026-02-30", &BTreeMap::new()).is_some());
        let held = FinancialIntent::Depreciate(FinancialDepreciateRequest {
            expected_version: 2,
            period_id: "per1".to_owned(),
            entry_date: "2026-02-15".to_owned(),
            dimensions: BTreeMap::new(),
            idempotency_key: "assets-financial-test-key".to_owned(),
        });
        assert_eq!(held.action(), "depreciate");
        assert_eq!(held.expected_version(), 2);
        let mut same = held.clone();
        if let FinancialIntent::Depreciate(request) = &mut same {
            request.period_id = "  per1  ".to_owned();
            request.idempotency_key = "assets-financial-other-key".to_owned();
        }
        assert!(same_financial_intent(&held, &same));
        let mut changed = held.clone();
        if let FinancialIntent::Depreciate(request) = &mut changed {
            request.entry_date = "2026-03-15".to_owned();
        }
        assert!(!same_financial_intent(&held, &changed));
        let done = FinancialDone::Depreciate(FinancialDepreciateOutcome {
            id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            journal_id: "jrn-dep-1".to_owned(),
            amount: "31.07".to_owned(),
        });
        assert!(financial_done_matches(&done, &held, "fa1"));
        let zero = FinancialDone::Depreciate(FinancialDepreciateOutcome {
            id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            journal_id: "jrn-dep-1".to_owned(),
            amount: "0.00".to_owned(),
        });
        assert!(!financial_done_matches(&zero, &held, "fa1"));
    }

    #[test]
    fn financial_depreciate_sequence_preview_follows_history() {
        let mut view = financial_detail("fa1");
        view.detail.in_service_date = "2026-01-15".to_owned();
        assert_eq!(financial_next_month(&view).as_deref(), Some("2026-01-31"));
        assert_eq!(
            financial_depreciate_input_error(&view, "per1", "2026-01-20", &BTreeMap::new()),
            None
        );
        assert!(
            financial_depreciate_input_error(&view, "per1", "2026-02-15", &BTreeMap::new())
                .is_some()
        );
        assert!(
            financial_depreciate_input_error(&view, "per1", "2026-01-01", &BTreeMap::new())
                .is_some()
        );
        view.depreciations.push(FinancialDepreciation {
            id: "dep1".to_owned(),
            month: "2026-01".to_owned(),
            entry_date: "2026-01-31".to_owned(),
            amount_minor: 100,
            journal_id: "j-dep-1".to_owned(),
        });
        assert_eq!(financial_next_month(&view).as_deref(), Some("2026-02-28"));
        assert_eq!(
            financial_depreciate_input_error(&view, "per1", "2026-02-15", &BTreeMap::new()),
            None
        );
    }

    #[test]
    fn financial_journal_links_use_canonical_href_and_skip_invalid() {
        let mut view = financial_detail("f1");
        view.detail.activation_journal_id = Some("j-act".to_owned());
        view.disposals.push(FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "f1".to_owned(),
            status: "posted".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 500,
            journal_id: Some("j-disp".to_owned()),
            period_id: Some("p1".to_owned()),
            proceeds_account_id: Some("bank-1".to_owned()),
            evidence_ref: Some("Scrap certificate 7".to_owned()),
            created_by: Some("u-prep".to_owned()),
            decided_by: None,
            can_post: false,
            can_cancel: false,
        });
        view.depreciations.push(FinancialDepreciation {
            id: "dep1".to_owned(),
            month: "2026-02".to_owned(),
            entry_date: "2026-02-01".to_owned(),
            amount_minor: 100,
            journal_id: "j-dep".to_owned(),
        });
        let links = financial_journal_links("acme", &view);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].title, "Acquisition journal evidence");
        assert_eq!(links[0].amount, "/holdings/acme/finance/accounting/journals/j-act");
        assert_eq!(links[1].title, "Disposal journal evidence");
        assert_eq!(links[1].amount, "/holdings/acme/finance/accounting/journals/j-disp");
        assert_eq!(links[2].title, "Journal evidence");
        assert_eq!(links[2].amount, "/holdings/acme/finance/accounting/journals/j-dep");
        view.detail.activation_journal_id = Some("a/b".to_owned());
        view.disposals[0].journal_id = Some("  ".to_owned());
        view.depreciations[0].journal_id = "x?y".to_owned();
        assert!(financial_journal_links("acme", &view).is_empty());
        assert!(financial_journal_links("a/b", &financial_detail("f1")).is_empty());
    }

    #[test]
    fn disposal_record_text_shows_period_evidence_and_actors() {
        let mut view = financial_detail("f1");
        view.periods.push(PeriodOption {
            id: "p1".to_owned(),
            name: "Jan 2026".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            state: "closed".to_owned(),
            version: None,
        });
        view.accounts.push(AccountOption {
            id: "bank-1".to_owned(),
            chart_id: "ch1".to_owned(),
            code: "1101".to_owned(),
            name: "Bank".to_owned(),
            category: "asset".to_owned(),
            currency: Some("THB".to_owned()),
            control_kind: None,
            status: Some("active".to_owned()),
        });
        let disposal = FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "f1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 50_000,
            journal_id: None,
            period_id: Some("p1".to_owned()),
            proceeds_account_id: Some("bank-1".to_owned()),
            evidence_ref: Some("Scrap certificate 7".to_owned()),
            created_by: Some("u-prep".to_owned()),
            decided_by: None,
            can_post: true,
            can_cancel: true,
        };
        assert_eq!(
            disposal_record_text(&view, &disposal),
            "Period Jan 2026 · Scrap certificate 7 · Proceeds account 1101 · Bank · Prepared by u-prep"
        );
        assert_eq!(
            disposal_row(&disposal).sub,
            "Period p1 · Scrap certificate 7 · Proceeds account bank-1 · Prepared by u-prep"
        );
        view.disposals.push(disposal);
        assert_eq!(disposal_rows(&view)[0].sub, disposal_row(&view.disposals[0]).sub.replace("Period p1", "Period Jan 2026").replace("Proceeds account bank-1", "Proceeds account 1101 · Bank"));
        let unresolved = FinancialDisposal {
            proceeds_account_id: Some("bank-9".to_owned()),
            ..view.disposals[0].clone()
        };
        assert_eq!(
            disposal_record_text(&view, &unresolved),
            "Period Jan 2026 · Scrap certificate 7 · Proceeds account bank-9 · Prepared by u-prep"
        );
        let legacy = FinancialDisposal {
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            ..view.disposals[0].clone()
        };
        assert_eq!(disposal_record_text(&view, &legacy), "");
        assert_eq!(disposal_row(&legacy).sub, "");
    }

    #[test]
    fn disposal_journal_receipt_and_row_show_posted_journals() {
        let mut done = FinancialDecideOutcome {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            journal_id: Some("j-disp".to_owned()),
            asset_version: 3,
            secondary_journal_ids: vec!["sj1".to_owned(), "sj2".to_owned()],
        };
        assert_eq!(
            disposal_journal_receipt(&done),
            "Journal j-disp · Secondary journals sj1, sj2"
        );
        done.secondary_journal_ids = vec![
            " sj1 ".to_owned(),
            String::new(),
            "sj1".to_owned(),
            "j-disp".to_owned(),
        ];
        assert_eq!(
            disposal_journal_receipt(&done),
            "Journal j-disp · Secondary journals sj1"
        );
        done.journal_id = None;
        done.secondary_journal_ids = Vec::new();
        assert_eq!(disposal_journal_receipt(&done), "");
        let mut disposal = FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            asset_version: 3,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 50_000,
            journal_id: Some(" j-disp ".to_owned()),
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: false,
            can_cancel: false,
        };
        assert_eq!(disposal_row(&disposal).sub, "Journal j-disp");
        disposal.journal_id = Some("  ".to_owned());
        assert_eq!(disposal_row(&disposal).sub, "");
    }

    #[test]
    fn work_pick_after_detail_clears_denied_selection() {
        let picked = Some("2".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(work_pick_after_detail(&picked, Some(&denied)), None);
        let missing_scope = Err(AssetsError::NotFound);
        assert_eq!(work_pick_after_detail(&picked, Some(&missing_scope)), None);
        let missing = Ok(None);
        assert_eq!(work_pick_after_detail(&picked, Some(&missing)), None);
        let sign_in = Err(AssetsError::Unauthorized);
        assert_eq!(
            work_pick_after_detail(&picked, Some(&sign_in)),
            picked.clone()
        );
        let conflict = Err(AssetsError::Conflict("changed".to_owned()));
        assert_eq!(
            work_pick_after_detail(&picked, Some(&conflict)),
            picked.clone()
        );
        let current = Ok(Some(work_detail("2")));
        assert_eq!(work_pick_after_detail(&picked, Some(&current)), picked.clone());
        assert_eq!(work_pick_after_detail(&picked, None), picked);
    }

    #[test]
    fn plan_pick_after_detail_clears_denied_selection() {
        let picked = Some("2".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(plan_pick_after_detail(&picked, Some(&denied)), None);
        let missing_scope = Err(AssetsError::NotFound);
        assert_eq!(plan_pick_after_detail(&picked, Some(&missing_scope)), None);
        let missing = Ok(None);
        assert_eq!(plan_pick_after_detail(&picked, Some(&missing)), None);
        let sign_in = Err(AssetsError::Unauthorized);
        assert_eq!(
            plan_pick_after_detail(&picked, Some(&sign_in)),
            picked.clone()
        );
        let conflict = Err(AssetsError::Conflict("changed".to_owned()));
        assert_eq!(
            plan_pick_after_detail(&picked, Some(&conflict)),
            picked.clone()
        );
        let current = Ok(Some(plan_detail("2")));
        assert_eq!(plan_pick_after_detail(&picked, Some(&current)), picked.clone());
        assert_eq!(plan_pick_after_detail(&picked, None), picked);
    }

    #[test]
    fn selected_work_detail_hides_stale_record_after_pick_switch() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(work_detail("1")));
        assert!(selected_work_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_work_detail(&picked, Some(&denied)).is_none());
        let missing = Ok(None);
        assert!(selected_work_detail(&picked, Some(&missing)).is_none());
        assert!(selected_work_detail(&picked, None).is_none());
        let current = Ok(Some(work_detail("2")));
        assert_eq!(
            selected_work_detail(&picked, Some(&current)).map(|view| view.work.id.as_str()),
            Some("2")
        );
    }

    #[test]
    fn selected_plan_detail_hides_stale_record_after_pick_switch() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(plan_detail("1")));
        assert!(selected_plan_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_plan_detail(&picked, Some(&denied)).is_none());
        let missing = Ok(None);
        assert!(selected_plan_detail(&picked, Some(&missing)).is_none());
        assert!(selected_plan_detail(&picked, None).is_none());
        let current = Ok(Some(plan_detail("2")));
        assert_eq!(
            selected_plan_detail(&picked, Some(&current)).map(|view| view.plan.id.as_str()),
            Some("2")
        );
    }

    #[test]
    fn ctx_scope_changes_on_switch() {
        let base = ctx_scope("acme", 0x1000, "a1");
        assert_eq!(base, ctx_scope("acme", 0x1000, "a1"));
        assert_ne!(base, ctx_scope("northstar", 0x1000, "a1"));
        assert_ne!(base, ctx_scope("acme", 0x2000, "a1"));
        assert_ne!(base, ctx_scope("acme", 0x1000, "a2"));
        let stamped = scoped_key("acme", "co1|u-1", "a1");
        assert_eq!(stamped, scoped_key("acme", "co1|u-1", "a1"));
        assert_ne!(stamped, scoped_key("acme", "co1|u-2", "a1"));
        assert_ne!(stamped, scoped_key("acme", "co2|u-1", "a1"));
        assert_ne!(stamped, scoped_key("acme", "co1|u-1", "a2"));
    }
}

#[cfg(test)]
mod physical_register_screen_tests {
    use crate::port::FinancialDetail;

    use super::*;

    fn link(id: &str) -> FinancialLink {
        FinancialLink {
            id: id.to_owned(),
            code: "AST-1".to_owned(),
            name: "Pump".to_owned(),
            status: "in_service".to_owned(),
            version: 2,
        }
    }

    fn fin_view(status: &str, links: Vec<FinancialLink>) -> FinancialDetailView {
        FinancialDetailView {
            detail: FinancialDetail {
                id: "fa1".to_owned(),
                asset_number: "FIN-1".to_owned(),
                name: "Pump".to_owned(),
                status: status.to_owned(),
                version: 1,
                currency: "THB".to_owned(),
                cost_minor: 1000,
                book_value_minor: 1000,
                chart_id: String::new(),
                account_id: String::new(),
                depreciation_account_id: None,
                depreciation_expense_account_id: None,
                residual_minor: 0,
                useful_life_months: 36,
                in_service_date: String::new(),
                accumulated_depreciation_minor: 0,
                activation_journal_id: None,
                can_edit: false,
                can_cancel: false,
                can_recognize: false,
                can_prepare_disposal: false,
            },
            context_key: None,
            can_register_physical: false,
            disposals: Vec::new(),
            events: Vec::new(),
            depreciations: Vec::new(),
            physical_links: links,
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: false,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    fn fin_page(ctx: Option<&str>, available: bool, can: bool) -> FinancialPage {
        FinancialPage {
            available,
            context_key: ctx.map(str::to_owned),
            unavailable_reason: None,
            can_create: false,
            can_read_physical_register: false,
            can_register_physical: can,
            items: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: false,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    #[test]
    fn register_href_builds_list_and_record_paths() {
        assert_eq!(
            register_href("acme", None),
            Some("/holdings/acme/services/assets/register".to_owned())
        );
        assert_eq!(
            register_href(" acme-1_a ", Some(" ast-1 ")),
            Some("/holdings/acme-1_a/services/assets/register/ast-1".to_owned())
        );
        assert_eq!(
            register_href("acme", Some("a_2.5:x")),
            Some("/holdings/acme/services/assets/register/a_2%2E5%3Ax".to_owned())
        );
        assert_eq!(
            register_href("acme", Some("...")),
            Some("/holdings/acme/services/assets/register/%2E%2E%2E".to_owned())
        );
    }

    #[test]
    fn register_href_rejects_unsafe_slug_and_id() {
        assert_eq!(register_href("", None), None);
        assert_eq!(register_href("  ", None), None);
        assert_eq!(register_href("a/b", None), None);
        assert_eq!(register_href("a.b", None), None);
        assert_eq!(register_href("a b", None), None);
        assert_eq!(register_href(&"x".repeat(181), None), None);
        assert_eq!(register_href("acme", Some("")), None);
        assert_eq!(register_href("acme", Some("   ")), None);
        assert_eq!(register_href("acme", Some("a/b")), None);
        assert_eq!(register_href("acme", Some("a?b")), None);
        assert_eq!(register_href("acme", Some("a#b")), None);
        assert_eq!(register_href("acme", Some("a b")), None);
        assert_eq!(register_href("acme", Some(&"x".repeat(181))), None);
        assert_eq!(register_href("acme", Some(".")), None);
        assert_eq!(register_href("acme", Some("..")), None);
        assert_eq!(register_href("acme", Some(" .. ")), None);
    }

    #[test]
    fn linked_register_rows_link_valid_records_and_keep_invalid_visible() {
        let rows = linked_register_rows(
            "acme",
            &[link("ast-1"), link("bad/id"), link("ast-2")],
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "ast-1");
        assert_eq!(rows[0].title, "AST-1 · Pump · in_service");
        assert_eq!(rows[0].sub, "v2");
        assert_eq!(
            rows[0].amount,
            "/holdings/acme/services/assets/register/ast-1"
        );
        assert_eq!(rows[1].id, "bad/id");
        assert_eq!(rows[1].amount, "");
        assert_eq!(
            rows[2].amount,
            "/holdings/acme/services/assets/register/ast-2"
        );
        assert!(linked_register_rows("", &[link("ast-1")])[0].amount.is_empty());
        assert!(linked_register_rows("acme", &[]).is_empty());
    }

    #[test]
    fn register_prompt_visible_needs_flag_in_service_and_no_links() {
        assert!(register_prompt_visible(
            true,
            &fin_view("in_service", Vec::new())
        ));
        assert!(!register_prompt_visible(
            false,
            &fin_view("in_service", Vec::new())
        ));
        assert!(!register_prompt_visible(
            true,
            &fin_view("draft", Vec::new())
        ));
        assert!(!register_prompt_visible(
            true,
            &fin_view("in_service", vec![link("ast-1")])
        ));
    }

    #[test]
    fn register_prompt_trusted_denies_mismatch_and_missing_context() {
        let sized = |ctx: Option<&str>| {
            let mut sized = fin_view("in_service", Vec::new());
            sized.context_key = ctx.map(str::to_owned);
            sized.can_register_physical = true;
            sized
        };
        let view = sized(Some("ctx-a"));
        assert!(register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &view
        ));
        assert!(register_prompt_trusted(
            Some(&fin_page(Some(" ctx-a "), true, true)),
            &view
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-b"), true, true)),
            &view
        ));
        assert!(!register_prompt_trusted(None, &view));
        assert!(!register_prompt_trusted(
            Some(&fin_page(None, true, true)),
            &view
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &sized(None)
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(None, true, true)),
            &sized(None)
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some(""), true, true)),
            &sized(Some(""))
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), false, true)),
            &view
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, false)),
            &view
        ));
        let mut unflagged = sized(Some("ctx-a"));
        unflagged.can_register_physical = false;
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &unflagged
        ));
        let mut draft = fin_view("draft", Vec::new());
        draft.context_key = Some("ctx-a".to_owned());
        draft.can_register_physical = true;
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &draft
        ));
        let mut linked = fin_view("in_service", vec![link("ast-1")]);
        linked.context_key = Some("ctx-a".to_owned());
        linked.can_register_physical = true;
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &linked
        ));
    }

    #[test]
    fn register_prompt_detail_uses_view_flag_and_retains_conditions() {
        let mut ready = fin_view("in_service", Vec::new());
        assert!(!register_prompt_detail(&ready));
        ready.can_register_physical = true;
        assert!(register_prompt_detail(&ready));
        let mut draft = fin_view("draft", Vec::new());
        draft.can_register_physical = true;
        assert!(!register_prompt_detail(&draft));
        let mut linked = fin_view("in_service", vec![link("ast-1")]);
        linked.can_register_physical = true;
        assert!(!register_prompt_detail(&linked));
    }

    #[test]
    fn retry_after_reject_allows_confirmed_rejections_only() {
        assert!(retry_after_reject(&AssetsError::Invalid("x".to_owned())));
        assert!(retry_after_reject(&AssetsError::Conflict("x".to_owned())));
        assert!(retry_after_reject(&AssetsError::Forbidden));
        assert!(retry_after_reject(&AssetsError::Unauthorized));
        assert!(retry_after_reject(&AssetsError::NotFound));
        assert!(!retry_after_reject(&AssetsError::Unavailable(
            "x".to_owned()
        )));
    }
}

#[cfg(test)]
mod sign_in_href_tests {
    use super::*;

    #[test]
    fn sign_in_href_offers_login_only_for_signed_out_state() {
        assert_eq!(sign_in_href(&AssetsError::Unauthorized), Some("/login"));
        assert_eq!(sign_in_href(&AssetsError::Forbidden), None);
        assert_eq!(sign_in_href(&AssetsError::NotFound), None);
        assert_eq!(
            sign_in_href(&AssetsError::Conflict("changed".to_owned())),
            None
        );
        assert_eq!(
            sign_in_href(&AssetsError::Unavailable("down".to_owned())),
            None
        );
        assert_eq!(sign_in_href(&AssetsError::Invalid("bad".to_owned())), None);
    }
}

#[cfg(test)]
mod plan_close_guard_tests {
    use super::*;

    #[test]
    fn revise_edits_are_dirty_until_reverted_or_held() {
        assert!(!revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Other", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "high", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u9", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "14", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-02-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "UTC", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "3", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "why", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", true
        ));
        assert!(!revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "  ", false
        ));
    }

    #[test]
    fn plan_action_edits_are_dirty_until_reverted_or_held() {
        assert!(!plan_action_dirty("activate", "activate", "", false));
        assert!(plan_action_dirty("pause", "activate", "", false));
        assert!(plan_action_dirty("activate", "activate", "why", false));
        assert!(plan_action_dirty("activate", "activate", "", true));
        assert!(!plan_action_dirty("activate", "activate", "  ", false));
    }

    #[test]
    fn finance_asset_href_targets_linked_finance_record() {
        assert_eq!(
            finance_asset_href("acme", "fin-1"),
            Some("/holdings/acme/services/assets/accounting/fin-1".to_owned())
        );
        assert_eq!(
            finance_asset_href(" acme ", " fin-1 "),
            Some("/holdings/acme/services/assets/accounting/fin-1".to_owned())
        );
        assert_eq!(finance_asset_href("", "fin-1"), None);
        assert_eq!(finance_asset_href("acme", ""), None);
        assert_eq!(finance_asset_href("acme", "  "), None);
        assert_eq!(finance_asset_href("acme", "."), None);
        assert_eq!(finance_asset_href("acme", ".."), None);
        assert_eq!(finance_asset_href("acme/x", "fin-1"), None);
        assert_eq!(finance_asset_href("acme", "../x"), None);
        assert_eq!(finance_asset_href("acme", "a/b"), None);
    }
}

#[cfg(test)]
mod financial_period_input_tests {
    use super::*;

    #[test]
    fn backwards_period_end_before_start_is_actionable() {
        assert_eq!(
            financial_period_input_error("2026-02", "2026-02-01", "2026-01-01"),
            Some("Period end must be on or after its start.")
        );
        assert_eq!(
            financial_period_input_error("2026-02", " 2026-02-01 ", " 2026-01-01 "),
            Some("Period end must be on or after its start.")
        );
    }

    #[test]
    fn forward_and_single_day_periods_pass() {
        assert_eq!(
            financial_period_input_error("2026-01", "2026-01-01", "2026-01-31"),
            None
        );
        assert_eq!(
            financial_period_input_error("2026-01", "2026-01-01", "2026-01-01"),
            None
        );
    }

    #[test]
    fn invalid_dates_and_name_keep_prior_errors() {
        assert_eq!(
            financial_period_input_error("2026-01", "2026-13-01", "2026-01-01"),
            Some("Enter valid period dates.")
        );
        assert_eq!(
            financial_period_input_error("", "2026-02-01", "2026-01-01"),
            Some("Enter a period name between 1 and 100 characters.")
        );
    }
}
