import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import {
  createWorkflowCommandGuards,
  workflowActiveContext,
  workflowActiveGrant,
} from '@erpx/identity-access-server/public/workflow-command-authority';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import type { CommandActor } from '@erpx/workflow-server/public/native/commands';
import {
  isNativeOwnerWrite,
  type NativeOwnerWrite,
} from '@erpx/collaboration-server/adapters/native-owner-write';
import {
  nativeCollaborationCommand,
  type NativeCollaborationFollowup,
} from '@erpx/collaboration-server/adapters/native-collaboration-command';

/**
 * Run guard effects in their original order on the caller's unit. Lazy
 * native descriptors (no `sql` string, e.g. the identity plan guards)
 * execute through their own `run()`, which captures the caller database
 * at creation; they are not driver statements and must never enter a
 * batch. Real prepared statements batch on the caller database, so a
 * statement bound to another database still fails closed with
 * `CROSS_DATABASE_TRANSACTION`. Marker descriptors receive the caller
 * database explicitly through `withContext` before they run.
 */
async function runGuardEffects(database: SqlDatabase, effects: SqlStatement[], actor: CommandActor, key: string): Promise<void> {
  const pending: SqlStatement[] = [];
  const flush = async () => { if (pending.length) await database.batch(pending.splice(0)); };
  for (const item of effects) {
    const effect = (item && typeof (item as { then?: unknown }).then === 'function' ? await item : item) as SqlStatement;
    if (!effect) continue;
    const candidate = effect as SqlStatement & { sql?: unknown; __nativeWrite?: boolean; __nativeGuard?: boolean; withContext?: (context: { companyId: string; userId?: string; assignmentId?: string; db: SqlDatabase; key: string; now: number }) => SqlStatement };
    if ((candidate.__nativeWrite === true || candidate.__nativeGuard === true) && typeof candidate.withContext === 'function') {
      await flush();
      await candidate.withContext({ companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, db: database, key, now: Date.now() }).run();
    } else if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
      await flush();
      await candidate.run();
    } else pending.push(effect);
  }
  await flush();
}

const errorCode = (error: unknown): string | undefined =>
  error && typeof error === 'object' ? (error as { code?: unknown }).code as string | undefined : undefined;

/**
 * Collaboration-native commit boundary. Replay, work-context, IAM and
 * assignment guards stay on the caller's serializable unit; the owner statement
 * family and the workflow receipt/audit/outbox ledger execute together in one
 * native Collaboration command. No TypeScript writer or fallback remains
 * at any of the seven adapters that route through here.
 */
export async function nativeCollaborationCommit<Result>(
  database: SqlDatabase,
  actor: CommandActor,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  _eventScope?: Pick<CommandActor, 'companyId' | 'branchId' | 'departmentId'>,
  _boundary?: unknown,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');

  const prior = await replayCommand<Result>(database, actor, key, operation, recordId, input);
  if (prior) return prior;

  const prepared = await prepareOwnerCommandStatements(
    database, actor, key, operation, input, recordId, version, effects,
  );
  const writes: NativeCollaborationFollowup[] = [];
  const guards: SqlStatement[] = [];
  for (const effect of prepared) {
    if (isNativeOwnerWrite(effect)) {
      const write = effect as NativeOwnerWrite;
      writes.push({ kind: write.kind, values: [...write.values], ...(write.target ? { target: write.target } : {}) });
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
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
  };

  const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);
  try {
    await runGuardEffects(database, [
      ...workContextGuards(database, actor, key),
      ...iamMutationGuards(database, actor, key),
      workflowAssignmentGuard(database, actor, key),
      ...guards,
    ], actor, key);
  } catch (error) {
    const constraint = financialConstraintError(error);
    if (constraint) throw constraint;
    if (errorCode(error) === '23514') {
      const conflict = new BusinessRuleError(409, 'CONFLICT', 'The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');
      conflict.cause = error;
      throw conflict;
    }
    throw error;
  }

  const kind = writes.length ? writes[0].kind : 'collab_ledger_noop';
  const values = writes.length ? writes[0].values : [key];
  const followups = writes.slice(1);
  try {
    await nativeCollaborationCommand(
      actor as WorkContext,
      kind,
      values,
      key,
      Date.now(),
      { operation, recordId, requestHash, result, authority },
      followups,
      database,
      writes[0]?.target,
    );
  } catch (error) {
    const code = errorCode(error);
    if (code === '40001' || code === '40P01') throw error;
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
    throw financialConstraintError(error) ?? error;
  }
  await clearWorkflowCommandAssertions(database, key).run();
  return result;
}

