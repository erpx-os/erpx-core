import { finalRootOwnerProjectionSources as collaborationProjectionSources } from "@erpx/collaboration-server/public/final-root-owner-projection-sources";
import { finalRootOwnerProjectionSources } from "@erpx/projects-server/public/final-root-owner-projection-sources";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {participantSql} from '@erpx/workflow-server/public/approval-participant-projection';
import {socialPostScope} from '@erpx/collaboration-server/public/social-source-policy';
import {nativeOperationsFragment,OPERATIONS_FRAGMENT_EXECUTIVE_COHORT_OVERDUE_ALERT_T,OPERATIONS_FRAGMENT_EXECUTIVE_DELEGATION_WINDOW,OPERATIONS_FRAGMENT_TASK_COMPLETION_APPROVER,OPERATIONS_FRAGMENT_TASK_START_APPROVER} from './native-operations-plan';
import {operationsSocialTaskOriginExists} from './social-task-origin-exists';
import {operationsProjectSourceExists} from './project-source-exists';
import {operationsJoinSourceExists} from './join-source-exists';
import { ApiError } from "@erpx/platform-runtime-server/public/http";

export const operationsMetrics = [
  "open-operations-exceptions",
  "exception-resolution-time",
  "operations-escalations",
] as const;

export type OperationsMetricId = (typeof operationsMetrics)[number];

/**
 * Match the row boundary used by listTasks/getTask: the current reader must be
 * related to the task, and a conversation-derived task also requires access to
 * its source post. Executive never receives descriptions or task notes.
 */
export async function operationsTaskVisibility(actor: WorkContext, referenceAt = Date.now()) {
  const posts = await socialPostScope(actor, "p");
  const projectsProjectionSources = await finalRootOwnerProjectionSources();
  const access = `(
    iam_same_person(t.creator_user_id,?,t.company_id)
    OR iam_same_person(t.assignee_user_id,?,t.company_id)
    OR iam_same_person((${nativeOperationsFragment(OPERATIONS_FRAGMENT_EXECUTIVE_DELEGATION_WINDOW)},?,t.company_id)
    OR ${operationsProjectSourceExists(projectsProjectionSources.staff_projects,'sp',`sp.id=t.project_id AND sp.company_id=t.company_id
      AND iam_same_person(sp.owner_user_id,?,t.company_id)`)}
    OR ${operationsProjectSourceExists(projectsProjectionSources.staff_project_members,'pm','pm.project_id=t.project_id AND pm.user_id=?')}
    OR ${nativeOperationsFragment(OPERATIONS_FRAGMENT_TASK_START_APPROVER)}
    OR ${nativeOperationsFragment(OPERATIONS_FRAGMENT_TASK_COMPLETION_APPROVER)}
    OR ${await participantSql("task", "t")}
  )`;
  return {
    sql: `t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?)
      AND ${access}
      AND (NOT ${operationsSocialTaskOriginExists('ox','t.id')}
        OR ${operationsJoinSourceExists(collaborationProjectionSources.social_task_origins,'o',collaborationProjectionSources.social_posts,'p','p.id=o.post_id',`o.task_id=t.id AND ${posts.sql}`,' ','\n          ')})`,
    values: [
      actor.companyId,
      actor.branchId,
      actor.branchId,
      actor.departmentId,
      actor.departmentId,
      actor.userId,
      actor.userId,
      referenceAt,
      referenceAt,
      actor.userId,
      actor.userId,
      actor.userId,
      actor.userId,
      actor.userId,
      actor.userId,
      ...posts.bindings,
    ],
  };
}

export function operationsTaskCohort(
  metric: OperationsMetricId,
  alias: string,
  actor: WorkContext,
  filters: { from: string; to: string },
  referenceAt: number,
) {
  if (metric === "exception-resolution-time") {
    return {
      sql: `${alias}.state='completed' AND ${alias}.due_at<${alias}.updated_at
        AND ${alias}.updated_at>=? AND ${alias}.updated_at<?`,
      values: [Date.parse(filters.from), Date.parse(filters.to) + 86_400_000],
    };
  }

  const overdue = `${alias}.state NOT IN ('completed','cancelled') AND ${alias}.due_at<?`;
  if (metric === "operations-escalations") {
    if (alias !== 't')
      throw new ApiError(503, "OPERATIONS_NATIVE_PLAN_UNAVAILABLE", "The native Operations plan is unavailable.");
    return {
      sql: `${overdue} AND EXISTS(${nativeOperationsFragment(OPERATIONS_FRAGMENT_EXECUTIVE_COHORT_OVERDUE_ALERT_T)})`,
      values: [referenceAt, actor.userId],
    };
  }
  return { sql: overdue, values: [referenceAt] };
}

export function operationsTaskHref(id: string) {
  return `/staff-tasks/${encodeURIComponent(id)}`;
}
