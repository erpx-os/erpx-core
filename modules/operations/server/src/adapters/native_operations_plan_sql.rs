//! Native-owned caller-unit lock, fixed-write and fragment plans for
//! Operations.
//!
//! The exact `LOCK TABLE` statements, the attachments version-step write and
//! the fixed SQL fragments formerly embedded in Operations TypeScript
//! adapters live in one owner JSON contract. Rust binds the contract with
//! `include_str!`; the TypeScript bridge imports the same file and prepares
//! the selected statement on the caller's already-open unit, so lock order
//! and transaction scope are unchanged. Fragment kinds return their exact
//! text for the trusted caller to compose into its own statement; any `?`
//! binds inside a fragment stay owned by that embedding caller. Unknown
//! kinds fail closed and no caller SQL is accepted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Owner caller-unit plan contract shared byte-for-byte with
/// `operations-caller-unit-plans.json`.
pub const OPERATIONS_CALLER_UNIT_PLANS_JSON: &str =
    include_str!("operations-caller-unit-plans.json");

#[derive(serde::Deserialize)]
struct Plans {
    lock: BTreeMap<String, String>,
    write: BTreeMap<String, String>,
    #[cfg(test)]
    fragment: BTreeMap<String, String>,
}

static PLANS: OnceLock<Plans> = OnceLock::new();

fn plans() -> &'static Plans {
    PLANS.get_or_init(|| {
        serde_json::from_str(OPERATIONS_CALLER_UNIT_PLANS_JSON)
            .expect("operations caller-unit plan contract must be valid JSON")
    })
}

/// Resolve one allow-listed lock kind to its exact owner statement.
pub fn lock_plan(kind: &str) -> Option<&'static str> {
    plans().lock.get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed lock kind.
pub fn lock_plan_bind_count(kind: &str) -> Option<usize> {
    lock_plan(kind).map(|sql| sql.matches('?').count())
}

/// Resolve one allow-listed fixed-write kind to its exact owner statement.
pub fn write_plan(kind: &str) -> Option<&'static str> {
    plans().write.get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed fixed-write kind.
pub fn write_plan_bind_count(kind: &str) -> Option<usize> {
    write_plan(kind).map(|sql| sql.matches('?').count())
}

/// Resolve one allow-listed fragment kind to its exact owner SQL text. The
/// embedding caller owns any `?` binds inside the fragment.
#[cfg(test)]
pub fn fragment_plan(kind: &str) -> Option<&'static str> {
    plans().fragment.get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed fragment kind. Binds inside a
/// fragment are carried by the embedding caller's statement, in place.
#[cfg(test)]
pub fn fragment_plan_bind_count(kind: &str) -> Option<usize> {
    fragment_plan(kind).map(|sql| sql.matches('?').count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fnv(value: &str) -> u64 {
        value.bytes().fold(0xcbf29ce484222325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        })
    }

    #[test]
    fn contract_is_closed_bounded_and_lock_or_fixed_write_only() {
        assert_eq!(fnv(OPERATIONS_CALLER_UNIT_PLANS_JSON), 0x15dd5c9ce0cb38aa);
        let plans = plans();
        assert_eq!(plans.lock.len(), 10);
        assert_eq!(plans.write.len(), 1);
        assert_eq!(plans.fragment.len(), 44);
        for (kind, sql) in &plans.lock {
            assert!(kind.starts_with("operations_lock_"), "{kind}");
            assert!(sql.starts_with("LOCK TABLE "), "{kind}:{sql}");
            assert!(sql.ends_with(" MODE"), "{kind}:{sql}");
            assert!(!sql.contains(';'), "{kind}");
            assert_eq!(lock_plan_bind_count(kind), Some(0), "{kind}");
        }
        for (kind, sql) in &plans.write {
            assert!(kind.starts_with("operations_write_"), "{kind}");
            assert!(sql.starts_with("UPDATE staff_tasks SET version=version+1"), "{kind}");
            assert!(sql.ends_with(" WHERE id=? AND version=?"), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert_eq!(write_plan_bind_count(kind), Some(3), "{kind}");
        }
        for (kind, sql) in &plans.fragment {
            assert!(kind.starts_with("operations_fragment_"), "{kind}");
            assert!(
                sql.starts_with("SELECT ") || sql.starts_with("EXISTS(") || sql.starts_with("(SELECT "),
                "{kind}:{sql}"
            );
            assert!(!sql.contains(';'), "{kind}");
        }
        assert!(lock_plan("operations_lock_unknown").is_none());
        assert!(lock_plan("SELECT 1").is_none());
        assert!(write_plan("operations_lock_legacy_routine_sources").is_none());
        assert!(fragment_plan("operations_fragment_unknown").is_none());
        assert!(fragment_plan("operations_lock_project_task_source").is_none());
        assert!(lock_plan("operations_fragment_exists_head").is_none());
    }

    #[test]
    fn fragments_keep_the_retired_literals_byte_exact() {
        assert_eq!(
            fragment_plan("operations_fragment_exists_head"),
            Some("EXISTS(SELECT 1 FROM ")
        );
        assert_eq!(
            fragment_plan("operations_fragment_exists_head_open_nl4"),
            Some("EXISTS(\n    SELECT 1 FROM ")
        );
        assert_eq!(fragment_plan_bind_count("operations_fragment_exists_head"), Some(0));
        for (kind, table) in [
            ("operations_fragment_settlement_tasks", "staff_tasks"),
            ("operations_fragment_settlement_templates", "routine_templates"),
            ("operations_fragment_settlement_schedules", "routine_schedules"),
            ("operations_fragment_settlement_pauses", "routine_schedule_pauses"),
            ("operations_fragment_settlement_delegations", "staff_task_delegations"),
            ("operations_fragment_settlement_exceptions", "operations_exceptions"),
            ("operations_fragment_settlement_policies", "operations_queue_policies"),
            ("operations_fragment_settlement_exception_events", "operations_exception_events"),
        ] {
            assert_eq!(
                fragment_plan(kind).map(str::to_string),
                Some(format!("SELECT * FROM {table}")),
                "{kind}"
            );
            assert_eq!(fragment_plan_bind_count(kind), Some(0), "{kind}");
        }
        assert_eq!(
            fragment_plan("operations_fragment_task_start_approver"),
            Some("EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=?)")
        );
        assert_eq!(
            fragment_plan("operations_fragment_task_completion_approver"),
            Some("EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=?)")
        );
        assert_eq!(fragment_plan_bind_count("operations_fragment_task_start_approver"), Some(1));
        assert_eq!(fragment_plan_bind_count("operations_fragment_task_completion_approver"), Some(1));
        assert_eq!(
            fragment_plan("operations_fragment_executive_delegation_window"),
            Some("SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id\n      AND sd.status='active' AND sd.starts_at<=? AND sd.expires_at>?\n      ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1")
        );
        assert_eq!(fragment_plan_bind_count("operations_fragment_executive_delegation_window"), Some(2));
        assert_eq!(
            fragment_plan("operations_fragment_executive_cohort_overdue_alert_t"),
            Some("SELECT 1 FROM (SELECT \"id\",\"company_id\",\"user_id\",\"record_type\",\"record_id\",\"record_version\",\"message\",\"created_at\",\"read_at\" FROM staff_notifications) n\n        WHERE n.company_id=t.company_id AND n.user_id=? AND n.record_type='staff_task_alert'\n          AND n.record_id=t.id AND n.record_version=t.version\n          AND n.id LIKE 'staff-task-alert-overdue-%'")
        );
        assert_eq!(fragment_plan_bind_count("operations_fragment_executive_cohort_overdue_alert_t"), Some(1));
        // Workforce actor-scope family (retired workforce-actor-scope-source
        // literals, byte-exact).
        assert_eq!(
            fragment_plan("operations_fragment_workforce_task_scope"),
            Some("(SELECT t.company_id,t.branch_id,t.department_id)")
        );
        assert_eq!(fragment_plan_bind_count("operations_fragment_workforce_task_scope"), Some(0));
        for (kind, sql, binds) in [
            ("operations_fragment_workforce_actor_scope_input_bound", "(SELECT ?::text company_id,?::text branch_id,?::text department_id)", 3),
            ("operations_fragment_workforce_actor_scope_input_handbook", "(SELECT a.company_id,?::text branch_id,?::text department_id)", 2),
            ("operations_fragment_workforce_actor_scope_input_workspace_clock", "(SELECT workspace_records.company_id company_id,workspace_records.branch_id,workspace_records.department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)", 0),
            ("operations_fragment_workforce_actor_scope_input_bound_clock", "(SELECT ?::text company_id,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)", 3),
            ("operations_fragment_workforce_actor_scope_exists_default", "SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ", 3),
            ("operations_fragment_workforce_actor_scope_exists_from_empty", "SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ", 3),
            ("operations_fragment_workforce_actor_scope_exists_table_empty", "SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ", 3),
            ("operations_fragment_workforce_actor_scope_exists_both_empty", "SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ", 3),
            ("operations_fragment_workforce_purchased_clock_workspace_head", "EXISTS(SELECT 1 FROM(SELECT workspace_records.company_id company_id,workspace_records.branch_id,workspace_records.department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)workforce_actor_scope WHERE ", 0),
            ("operations_fragment_workforce_purchased_clock_bound_head", "EXISTS(SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)workforce_actor_scope WHERE ", 3),
        ] {
            assert_eq!(fragment_plan(kind), Some(sql), "{kind}");
            assert_eq!(fragment_plan_bind_count(kind), Some(binds), "{kind}");
        }
        // Handover access family (retired handover-policy,
        // task-approver-access-source and task-delegation-source
        // literals, byte-exact).
        for (kind, sql, binds) in [
            ("operations_fragment_handover_staff_task_head_p", "SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=p.company_id", 0),
            ("operations_fragment_handover_staff_task_head_social_stories", "SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=social_stories.company_id", 0),
            ("operations_fragment_handover_staff_task_head_hp", "SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=hp.company_id", 0),
            ("operations_fragment_handover_approver_ht_start_a_user_id", "EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=a.user_id)", 0),
            ("operations_fragment_handover_approver_ht_completion_a_user_id", "EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=a.user_id)", 0),
            ("operations_fragment_handover_approver_ht_start_hu", "EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=hu)", 0),
            ("operations_fragment_handover_approver_ht_completion_hu", "EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=hu)", 0),
            ("operations_fragment_handover_approver_ht_start_bound", "EXISTS(SELECT 1 FROM erpx_json_each(ht.start_approvers_json) WHERE value=?)", 1),
            ("operations_fragment_handover_approver_ht_completion_bound", "EXISTS(SELECT 1 FROM erpx_json_each(ht.completion_approvers_json) WHERE value=?)", 1),
            ("operations_fragment_task_approver_t_completion_v_user_id", "EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=v.user_id)", 0),
            ("operations_fragment_task_approver_project_task_record_start_v_user_id", "EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.start_approvers_json) WHERE value=v.user_id)", 0),
            ("operations_fragment_task_approver_project_task_record_completion_v_user_id", "EXISTS(SELECT 1 FROM erpx_json_each(project_task_record.completion_approvers_json) WHERE value=v.user_id)", 0),
            ("operations_fragment_handover_delegation_hd_a_user_id", "SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id)", 0),
            ("operations_fragment_handover_delegation_hd_hu", "SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,hu,ht.company_id)", 0),
            ("operations_fragment_handover_delegation_hd_bound", "SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(hd.delegate_user_id,?,ht.company_id)", 1),
            ("operations_fragment_handover_delegation_hd_empty_tail", "SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id\n      AND hd.company_id=ht.company_id AND hd.status='active'\n      AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint", 0),
            ("operations_fragment_delegation_work_task_file_source_viewer", "SELECT 1 FROM staff_task_delegations delegation WHERE delegation.task_id=work_task_file_source.id AND delegation.company_id=work_task_file_source.company_id AND delegation.status='active' AND delegation.starts_at<=${viewer}.now_ms AND delegation.expires_at>${viewer}.now_ms AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)", 0),
            ("operations_fragment_delegation_project_task_record_viewer", "SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id AND sd.company_id=project_task_record.company_id AND sd.status='active' AND sd.starts_at<=${viewer}.now_ms AND sd.expires_at>${viewer}.now_ms ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1", 0),
            ("operations_fragment_delegation_staff_task_t_floor_clock", "SELECT sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' AND sd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND sd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1", 0),
        ] {
            assert_eq!(fragment_plan(kind), Some(sql), "{kind}");
            assert_eq!(fragment_plan_bind_count(kind), Some(binds), "{kind}");
        }
    }

    #[test]
    fn locks_keep_the_retired_statements_byte_exact() {
        assert_eq!(
            lock_plan("operations_lock_project_task_source"),
            Some("LOCK TABLE staff_tasks IN SHARE ROW EXCLUSIVE MODE")
        );
        assert_eq!(
            lock_plan("operations_lock_project_settlement_sources"),
            Some("LOCK TABLE staff_tasks,routine_templates,routine_schedules IN SHARE MODE")
        );
        assert_eq!(
            lock_plan("operations_lock_work_settlement_sources"),
            Some(
                "LOCK TABLE staff_tasks,routine_templates,routine_schedules,routine_schedule_pauses,staff_task_delegations,operations_exceptions,operations_queue_policies,operations_exception_events IN SHARE MODE"
            )
        );
        assert_eq!(
            lock_plan("operations_lock_command_receipts"),
            Some("LOCK TABLE command_receipts IN SHARE MODE")
        );
        for kind in [
            "operations_lock_task_attachment_sources",
            "operations_lock_task_attachment_read_sources",
            "operations_lock_work_task_alert_sources",
            "operations_lock_work_task_purchase_sources",
            "operations_lock_evaluation_task_sources",
        ] {
            assert_eq!(
                lock_plan(kind),
                Some("LOCK TABLE staff_tasks,staff_task_delegations,routine_templates,routine_schedules IN SHARE ROW EXCLUSIVE MODE"),
                "{kind}"
            );
        }
    }

    #[test]
    fn fixed_write_keeps_the_retired_attachments_step_byte_exact() {
        assert_eq!(
            write_plan("operations_write_staff_task_version_step"),
            Some("UPDATE staff_tasks SET version=version+1,updated_at=? WHERE id=? AND version=?")
        );
    }
}
