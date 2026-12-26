import 'server-only';
import type { CommandActor } from '@erpx/workflow-server/domain/commands';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards, workflowActiveContext, workflowActiveGrant } from '@erpx/identity-access-server/public/workflow-command-authority';
import {
  isNativeWorkflowWrite,
  nativeWorkflowWrite,
  type NativeWorkflowWrite,
} from './native-workflow-write';

const { workflowWorkContextGuards, workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);
const errorCode = (error: unknown): string | undefined =>
  error && typeof error === 'object' ? (error as { code?: unknown }).code as string | undefined : undefined;

/**
 * Workflow-native commit boundary. Replay, work-context/IAM/assignment guards,
 * the owner statement family and the workflow receipt/audit/outbox ledger all
 * execute on the caller's serializable unit from fixed native plans. No
 * TypeScript `executeCommand` fallback remains at any adapter that routes
 * through here.
 */
export async function nativeWorkflowCommit<Result>(
  database: SqlDatabase,
  actor: CommandActor,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  eventScope?: Pick<CommandActor, 'companyId' | 'branchId' | 'departmentId'>,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');

  const prior = await replayCommand<Result>(database, actor, key, operation, recordId, input);
  if (prior) return prior;

  const now = Date.now();
  const prepared = await Promise.all(await prepareOwnerCommandStatements(
    database, actor, key, operation, input, recordId, version, effects,
  ));
  const writes: NativeWorkflowWrite[] = [];
  const guards: SqlStatement[] = [];
  for (const effect of prepared) {
    const kind = isNativeWorkflowWrite(effect) ? (effect as NativeWorkflowWrite).kind : null;
    if (kind && kind !== 'wf_native_command_assertions_3' && !kind.startsWith('wf_native_guard_')) {
      writes.push(effect as NativeWorkflowWrite);
    } else {
      guards.push(effect);
    }
  }
  const requestHash = await sha256(JSON.stringify({
    actor: actor.userId,
    assignment: actor.assignmentId,
    role: actor.role,
    authority: actor.authority,
    company: actor.companyId,
    branch: actor.branchId,
    department: actor.departmentId,
    operation,
    recordId,
    input,
  }));
  const authority = {
    role: actor.role,
    assignmentId: actor.assignmentId,
    iam: actor.iam,
    ...actor.authority,
    companyId: (eventScope ?? actor).companyId,
    branchId: (eventScope ?? actor).branchId,
    departmentId: (eventScope ?? actor).departmentId,
  };
  const context = { db: database, companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, key, now };
  const recordType = operation.split('.')[0] || operation;
  const ledger = (kind: string, values: readonly unknown[]) => nativeWorkflowWrite(kind, values).withContext(context);
  try {
    // Owner writes and the receipt/audit/outbox ledger share one batch, so
    // late source changes inside deferred triggers roll the whole command
    // back before any receipt is visible.
    const family: SqlStatement[] = [
      ...workflowWorkContextGuards(database, actor, key),
      ...iamMutationGuards(database, actor, key),
      workflowAssignmentGuard(database, actor, key),
      ...guards,
      ...writes.map(write => write.withContext(context)),
      ledger('wf_command_receipt', [key, operation, actor.userId, requestHash, recordId, JSON.stringify(result), now, JSON.stringify(authority)]),
      ledger('wf_command_authority', [actor.assignmentId, key]),
      ledger('wf_command_audit', [`wf-native-audit-${key}`, key, actor.userId, actor.assignmentId, operation, recordType, recordId, Math.max(version, 1), operation, now, key]),
      ledger('wf_command_outbox', [`wf-native-outbox-${key}`, key, operation, recordType, recordId, Math.max(version, 1), JSON.stringify({ ok: true, rows: 0, result }), now]),
    ];
    // Plan every native descriptor first, then run the whole family as one
    // batch. On a pooled database the batch is the single serializable
    // transaction, so a competing command's version guard observes the
    // winner's version (or aborts whole) instead of both guards passing at
    // the old version across split transactions. Inside a caller
    // transaction the batch runs on the pinned client without beginning or
    // committing, preserving the caller's unit.
    const resolved: SqlStatement[] = [];
    for (const effect of family) {
      const candidate = effect as SqlStatement & { planStatement?: () => Promise<SqlStatement>; sql?: unknown };
      if (typeof candidate.planStatement === 'function') {
        if (isNativeWorkflowWrite(effect)) effect.withContext(context);
        resolved.push(await candidate.planStatement());
        continue;
      }
      if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string')
        throw new ApiError(503, 'NATIVE_WORKFLOW_GUARD_UNPLANNED', 'A Workflow command guard cannot be planned into the commit batch.');
      resolved.push(effect);
    }
    await database.batch(resolved);
    return result;
  } catch (error) {
    const code = errorCode(error);
    if (code === '40001' || code === '40P01' || code === '23514') throw error;
    try {
      if (actor.authority) {
        const active = await workflowActiveContext(database, actor);
        if (
          !active ||
          active.revision !== actor.authority.revision ||
          active.assignment_id !== actor.assignmentId ||
          active.assignment_version !== actor.authority.assignmentVersion
        )
          throw new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before continuing.');
        if (!await workflowActiveGrant(database, actor, Date.now()))
          throw new BusinessRuleError(409, 'WORK_ROLE_UNAVAILABLE', 'Your selected assignment is no longer valid. Choose a work role again.');
      }
      const committed = await replayCommand<Result>(database, actor, key, operation, recordId, input);
      if (committed) return committed;
    } catch (inspection) {
      if (errorCode(inspection) !== '25P02') throw inspection;
    }
    const constraint = financialConstraintError(error);
    if (constraint) throw constraint;
    if (error instanceof ApiError && error.status >= 400 && error.status < 500) throw error;
    throw error;
  } finally {
    await clearWorkflowCommandAssertions(database, key).run().catch(() => undefined);
  }
}

