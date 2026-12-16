import 'server-only';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeOperationsFragment,OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_A_USER_ID,OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_BOUND,OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_HU,OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_A_USER_ID,OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_BOUND,OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_HU,OPERATIONS_FRAGMENT_TASK_APPROVER_PROJECT_TASK_RECORD_COMPLETION_V_USER_ID,OPERATIONS_FRAGMENT_TASK_APPROVER_PROJECT_TASK_RECORD_START_V_USER_ID,OPERATIONS_FRAGMENT_TASK_APPROVER_T_COMPLETION_V_USER_ID,OPERATIONS_FRAGMENT_TASK_COMPLETION_APPROVER,OPERATIONS_FRAGMENT_TASK_START_APPROVER} from './native-operations-plan';
/** Canonical task approver-access clause, planned by the native caller-unit
 *  fragment contract. The (alias, column, value) set is closed to the tuples
 *  production and registered callers render; every other tuple fails closed
 *  instead of composing caller bytes. */
const KINDS = new Map<string, string>([
  [JSON.stringify(['t', 'start', '?']), OPERATIONS_FRAGMENT_TASK_START_APPROVER],
  [JSON.stringify(['t', 'completion', '?']), OPERATIONS_FRAGMENT_TASK_COMPLETION_APPROVER],
  [JSON.stringify(['ht', 'start', 'a.user_id']), OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_A_USER_ID],
  [JSON.stringify(['ht', 'completion', 'a.user_id']), OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_A_USER_ID],
  [JSON.stringify(['ht', 'start', 'hu']), OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_HU],
  [JSON.stringify(['ht', 'completion', 'hu']), OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_HU],
  [JSON.stringify(['ht', 'start', '?']), OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_START_BOUND],
  [JSON.stringify(['ht', 'completion', '?']), OPERATIONS_FRAGMENT_HANDOVER_APPROVER_HT_COMPLETION_BOUND],
  [JSON.stringify(['t', 'completion', 'v.user_id']), OPERATIONS_FRAGMENT_TASK_APPROVER_T_COMPLETION_V_USER_ID],
  [JSON.stringify(['project_task_record', 'start', 'v.user_id']), OPERATIONS_FRAGMENT_TASK_APPROVER_PROJECT_TASK_RECORD_START_V_USER_ID],
  [JSON.stringify(['project_task_record', 'completion', 'v.user_id']), OPERATIONS_FRAGMENT_TASK_APPROVER_PROJECT_TASK_RECORD_COMPLETION_V_USER_ID],
]);
const unavailable = (): never => {
  throw new ApiError(503, 'OPERATIONS_NATIVE_PLAN_UNAVAILABLE', 'The native Operations plan is unavailable.');
};
export const approverJsonExistsSql = (alias: string, column: 'start' | 'completion', value: string) => {
  const kind = KINDS.get(JSON.stringify([alias, column, value]));
  if (!kind) return unavailable();
  return nativeOperationsFragment(kind);
};
