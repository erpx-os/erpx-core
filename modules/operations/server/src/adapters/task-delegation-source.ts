import 'server-only';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeOperationsFragment,OPERATIONS_FRAGMENT_DELEGATION_PROJECT_TASK_RECORD_VIEWER,OPERATIONS_FRAGMENT_DELEGATION_STAFF_TASK_T_FLOOR_CLOCK,OPERATIONS_FRAGMENT_DELEGATION_WORK_TASK_FILE_SOURCE_VIEWER,OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_A_USER_ID,OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_BOUND,OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_EMPTY_TAIL,OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_HU} from './native-operations-plan';
/** Canonical active-delegation clock window, planned by the native
 *  caller-unit fragment contract. The tuple set is closed to the exact
 *  renderings production and registered callers produce; every other tuple
 *  fails closed instead of composing caller bytes. */
const CLOCK = 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint';
const KINDS = new Map<string, string>([
  [JSON.stringify(['1', 'hd', 'ht.id', 'ht.company_id', CLOCK, '\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id)', ' ', '\n      AND ']), OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_A_USER_ID],
  [JSON.stringify(['1', 'hd', 'ht.id', 'ht.company_id', CLOCK, '\n      AND iam_same_person(hd.delegate_user_id,hu,ht.company_id)', ' ', '\n      AND ']), OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_HU],
  [JSON.stringify(['1', 'hd', 'ht.id', 'ht.company_id', CLOCK, '\n      AND iam_same_person(hd.delegate_user_id,?,ht.company_id)', ' ', '\n      AND ']), OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_BOUND],
  [JSON.stringify(['1', 'hd', 'ht.id', 'ht.company_id', CLOCK, '', ' ', '\n      AND ']), OPERATIONS_FRAGMENT_HANDOVER_DELEGATION_HD_EMPTY_TAIL],
  [JSON.stringify(['1', 'delegation', 'work_task_file_source.id', 'work_task_file_source.company_id', '${viewer}.now_ms', ' AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)', ' ', ' AND ']), OPERATIONS_FRAGMENT_DELEGATION_WORK_TASK_FILE_SOURCE_VIEWER],
  [JSON.stringify(['sd.delegate_user_id', 'sd', 'project_task_record.id', 'project_task_record.company_id', '${viewer}.now_ms', ' ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1', ' ', ' AND ']), OPERATIONS_FRAGMENT_DELEGATION_PROJECT_TASK_RECORD_VIEWER],
  [JSON.stringify(['sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version', 'sd', 't.id', 't.company_id', CLOCK, ' ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1', ' ', ' AND ']), OPERATIONS_FRAGMENT_DELEGATION_STAFF_TASK_T_FLOOR_CLOCK],
]);
const unavailable = (): never => {
  throw new ApiError(503, 'OPERATIONS_NATIVE_PLAN_UNAVAILABLE', 'The native Operations plan is unavailable.');
};
export const operationsActiveDelegationSql = (
  select: string,
  alias: string,
  task: string,
  company: string,
  clock: string,
  tail = '',
  sep = ' ',
  pad = ' AND ',
) => {
  const kind = KINDS.get(JSON.stringify([select, alias, task, company, clock, tail, sep, pad]));
  if (kind) return nativeOperationsFragment(kind);
  const viewer = /^([A-Za-z_][A-Za-z0-9_]*)\.now_ms$/.exec(clock)?.[1];
  if (viewer) {
    const normalized = JSON.stringify([select, alias, task, company, '${viewer}.now_ms', tail.replaceAll(`${viewer}.`, '${viewer}.'), sep, pad]);
    const viewerKind = KINDS.get(normalized);
    if (viewerKind) return nativeOperationsFragment(viewerKind).replaceAll('${viewer}', viewer);
  }
  return unavailable();
};
