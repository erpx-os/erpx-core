import "server-only";
import contract from "./operations-caller-unit-plans.json" with { type: "json" };
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict owner bridge for the native Operations caller-unit plan registry.
 *
 * Allow-listed lock, fixed-write and fragment kinds select one statement from
 * `operations-caller-unit-plans.json`, which Rust binds with `include_str!`.
 * The statement executes on the caller's already-open unit, so batch order and
 * transaction scope are unchanged. Fragment kinds return their exact text for
 * the trusted caller to compose; any `?` binds inside a fragment stay owned
 * by that caller's statement. This bridge accepts no caller SQL and has
 * no TypeScript fallback.
 */
export const OPERATIONS_LOCK_PROJECT_TASK_SOURCE = "operations_lock_project_task_source";
export const OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES = "operations_lock_project_settlement_sources";
export const OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES = "operations_lock_work_settlement_sources";
export const OPERATIONS_LOCK_TASK_ATTACHMENT_SOURCES = "operations_lock_task_attachment_sources";
export const OPERATIONS_LOCK_TASK_ATTACHMENT_READ_SOURCES = "operations_lock_task_attachment_read_sources";
export const OPERATIONS_LOCK_WORK_TASK_PURCHASE_SOURCES = "operations_lock_work_task_purchase_sources";
export const OPERATIONS_LOCK_EVALUATION_TASK_SOURCES = "operations_lock_evaluation_task_sources";
export const OPERATIONS_WRITE_STAFF_TASK_VERSION_STEP = "operations_write_staff_task_version_step";
export const OPERATIONS_FRAGMENT_EXISTS_HEAD = "operations_fragment_exists_head";
export const OPERATIONS_FRAGMENT_EXISTS_HEAD_OPEN_NL4 = "operations_fragment_exists_head_open_nl4";
export const OPERATIONS_FRAGMENT_SETTLEMENT_TASKS = "operations_fragment_settlement_tasks";
export const OPERATIONS_FRAGMENT_SETTLEMENT_TEMPLATES = "operations_fragment_settlement_templates";
export const OPERATIONS_FRAGMENT_SETTLEMENT_SCHEDULES = "operations_fragment_settlement_schedules";
export const OPERATIONS_FRAGMENT_SETTLEMENT_PAUSES = "operations_fragment_settlement_pauses";
export const OPERATIONS_FRAGMENT_SETTLEMENT_DELEGATIONS = "operations_fragment_settlement_delegations";
export const OPERATIONS_FRAGMENT_SETTLEMENT_EXCEPTIONS = "operations_fragment_settlement_exceptions";
export const OPERATIONS_FRAGMENT_SETTLEMENT_POLICIES = "operations_fragment_settlement_policies";
export const OPERATIONS_FRAGMENT_SETTLEMENT_EXCEPTION_EVENTS = "operations_fragment_settlement_exception_events";
export const OPERATIONS_FRAGMENT_TASK_START_APPROVER = "operations_fragment_task_start_approver";
export const OPERATIONS_FRAGMENT_TASK_COMPLETION_APPROVER = "operations_fragment_task_completion_approver";
export const OPERATIONS_FRAGMENT_EXECUTIVE_DELEGATION_WINDOW = "operations_fragment_executive_delegation_window";
export const OPERATIONS_FRAGMENT_EXECUTIVE_COHORT_OVERDUE_ALERT_T = "operations_fragment_executive_cohort_overdue_alert_t";
export const OPERATIONS_FRAGMENT_WORKFORCE_TASK_SCOPE = "operations_fragment_workforce_task_scope";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_BOUND = "operations_fragment_workforce_actor_scope_input_bound";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_HANDBOOK = "operations_fragment_workforce_actor_scope_input_handbook";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_WORKSPACE_CLOCK = "operations_fragment_workforce_actor_scope_input_workspace_clock";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_INPUT_BOUND_CLOCK = "operations_fragment_workforce_actor_scope_input_bound_clock";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_DEFAULT = "operations_fragment_workforce_actor_scope_exists_default";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_FROM_EMPTY = "operations_fragment_workforce_actor_scope_exists_from_empty";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_TABLE_EMPTY = "operations_fragment_workforce_actor_scope_exists_table_empty";
export const OPERATIONS_FRAGMENT_WORKFORCE_ACTOR_SCOPE_EXISTS_BOTH_EMPTY = "operations_fragment_workforce_actor_scope_exists_both_empty";
export const OPERATIONS_FRAGMENT_WORKFORCE_PURCHASED_CLOCK_WORKSPACE_HEAD = "operations_fragment_workforce_purchased_clock_workspace_head";
export const OPERATIONS_FRAGMENT_WORKFORCE_PURCHASED_CLOCK_BOUND_HEAD = "operations_fragment_workforce_purchased_clock_bound_head";
export const OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_P = "operations_fragment_handover_staff_task_head_p";
export const OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_SOCIAL_STORIES = "operations_fragment_handover_staff_task_head_social_stories";
export const OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_HP = "operations_fragment_handover_staff_task_head_hp";
export const OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_A_USER_ID = "operations_fragment_handover_approver_ht_start_a_user_id";
export const OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_A_USER_ID = "operations_fragment_handover_approver_ht_completion_a_user_id";
export const OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_HU = "operations_fragment_handover_approver_ht_start_hu";
export const OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_HU = "operations_fragment_handover_approver_ht_completion_hu";
export const OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_BOUND = "operations_fragment_handover_approver_ht_start_bound";
export const OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_BOUND = "operations_fragment_handover_approver_ht_completion_bound";
export const OPERATIONS_FRAGMENT_TASK_APPROVER_T_COMPLETION_V_USER_ID = "operations_fragment_task_approver_t_completion_v_user_id";
export const OPERATIONS_FRAGMENT_TASK_APPROVER_PROJECT_TASK_RECORD_START_V_USER_ID = "operations_fragment_task_approver_project_task_record_start_v_user_id";
export const OPERATIONS_FRAGMENT_TASK_APPROVER_PROJECT_TASK_RECORD_COMPLETION_V_USER_ID = "operations_fragment_task_approver_project_task_record_completion_v_user_id";
export const OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_A_USER_ID = "operations_fragment_handover_delegation_hd_a_user_id";
export const OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_HU = "operations_fragment_handover_delegation_hd_hu";
export const OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_BOUND = "operations_fragment_handover_delegation_hd_bound";
export const OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_EMPTY_TAIL = "operations_fragment_handover_delegation_hd_empty_tail";
export const OPERATIONS_FRAGMENT_DELEGATION_WORK_TASK_FILE_SOURCE_VIEWER = "operations_fragment_delegation_work_task_file_source_viewer";
export const OPERATIONS_FRAGMENT_DELEGATION_PROJECT_TASK_RECORD_VIEWER = "operations_fragment_delegation_project_task_record_viewer";
export const OPERATIONS_FRAGMENT_DELEGATION_STAFF_TASK_T_FLOOR_CLOCK = "operations_fragment_delegation_staff_task_t_floor_clock";

type Group = "lock" | "write" | "fragment";
const plans = contract as Readonly<Record<Group, Readonly<Record<string, string>>>>;

function planned(group: Group, kind: string, database: SqlDatabase, values: readonly unknown[]): SqlStatement {
  if (!/^operations_(?:lock|write|fragment)_[a-z0-9_]{1,100}$/.test(kind) || !Object.hasOwn(plans[group], kind))
    throw new ApiError(503, "OPERATIONS_NATIVE_PLAN_UNAVAILABLE", "The native Operations plan is unavailable.");
  const sql = plans[group][kind]!;
  if (sql.split("?").length - 1 !== values.length)
    throw new ApiError(503, "OPERATIONS_NATIVE_PLAN_UNAVAILABLE", "The native Operations plan is unavailable.");
  return nativeStatement(database, { sql, values: [...values] });
}

/** Prepare one allow-listed caller-unit lock for a batch or open unit. */
export function nativeOperationsLock(kind: string, database: SqlDatabase, values: readonly unknown[] = []): SqlStatement {
  return planned("lock", kind, database, values);
}

/** Prepare one allow-listed fixed owner write for the caller's open unit. */
export function nativeOperationsWrite(kind: string, database: SqlDatabase, values: readonly unknown[]): SqlStatement {
  return planned("write", kind, database, values);
}

/** Return the exact SQL text of one allow-listed fragment kind for a trusted
 * caller to compose into its own statement. Unknown kinds fail closed. */
export function nativeOperationsFragment(kind: string): string {
  if (!/^operations_fragment_[a-z0-9_]{1,100}$/.test(kind) || !Object.hasOwn(plans.fragment, kind))
    throw new ApiError(503, "OPERATIONS_NATIVE_PLAN_UNAVAILABLE", "The native Operations plan is unavailable.");
  return plans.fragment[kind]!;
}
