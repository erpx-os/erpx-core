import { finalRootOwnerProjectionSources as collaborationProjectionSources } from "@erpx/collaboration-server/public/final-root-owner-projection-sources";
import {projectTaskOwnerSql,projectTaskMemberSql,projectHandoverSourceSql} from "@erpx/projects-server/public/project-read-projections";
import {participantSql} from '@erpx/workflow-server/public/approval-participant-projection';
import {approverJsonExistsSql} from './task-approver-access-source';
import {operationsSocialTaskOriginExists} from './social-task-origin-exists';
import {operationsProjectSourceExists} from './project-source-exists';
import {operationsActiveDelegationSql} from './task-delegation-source';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {nativeOperationsFragment,OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_HP,OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_P,OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_SOCIAL_STORIES} from './native-operations-plan';

/** Same task-participant categories used by task reads, with an SQL user expression. */
function handoverTaskAccessSql(task: string, user: string) {
  return `(iam_same_person(${task}.creator_user_id,${user},${task}.company_id)
    OR iam_same_person(${task}.assignee_user_id,${user},${task}.company_id)
    OR EXISTS(${operationsActiveDelegationSql('1','hd',`${task}.id`,`${task}.company_id`,'floor(extract(epoch FROM clock_timestamp())*1000)::bigint',`\n      AND iam_same_person(hd.delegate_user_id,${user},${task}.company_id)`,' ','\n      AND ')})
    OR ${projectTaskOwnerSql(task,user)}
    OR ${projectTaskMemberSql(task,user)}
    OR ${approverJsonExistsSql(task,'start',user)}
    OR ${approverJsonExistsSql(task,'completion',user)}
    OR ${participantSql("task",task,user)})`;
}

/** Closed post aliases for the staff-task head, planned by the native
 *  caller-unit fragment contract; every other alias fails closed. */
const HEAD_KINDS = new Map<string, string>([
  ['p', OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_P],
  ['social_stories', OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_SOCIAL_STORIES],
  ['hp', OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_HP],
]);
const unavailable = (): never => {
  throw new ApiError(503, 'OPERATIONS_NATIVE_PLAN_UNAVAILABLE', 'The native Operations plan is unavailable.');
};

/** Handover text is hidden as soon as any linked source is no longer readable. */
export function handoverSourcesReadableSql(post: string, user: string) {
  const head = HEAD_KINDS.get(post);
  if (!head) return unavailable();
  return `(${post}.purpose<>'handover' OR NOT ${operationsProjectSourceExists(collaborationProjectionSources.social_post_sources,'hs',`hs.post_id=${post}.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        ${nativeOperationsFragment(head)}
          AND NOT ${operationsSocialTaskOriginExists('ho','ht.id')}
          AND ${handoverTaskAccessSql("ht", user)}))
      OR (hs.source_kind='staff_project' AND NOT EXISTS(${projectHandoverSourceSql(post, user)}))
    )`,' ','\n    ')})`;
}
