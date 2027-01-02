import 'server-only';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards } from '@erpx/identity-access-server/public/workflow-command-authority';
import { financialConstraintError, workContextGuards } from '@erpx/workflow-server/public/command-guards';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { nativeCommerceCommand } from './native-owner-write';

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

async function runEffects(db: SqlDatabase, actor: Pick<WorkContext, 'companyId' | 'userId' | 'assignmentId'>, key: string, effects: readonly unknown[]): Promise<SqlResult[]> {
  const results: SqlResult[] = [];
  const pending: SqlStatement[] = [];
  const flush = async () => { if (pending.length) results.push(...await db.batch(pending.splice(0))); };
  for (const item of effects) {
    const effect = (item && typeof (item as { then?: unknown }).then === 'function' ? await item : item) as SqlStatement;
    if (!effect) continue;
    const candidate = effect as SqlStatement & { sql?: unknown; __nativeWrite?: boolean; __nativeGuard?: boolean; withContext?: (context: { companyId: string; userId?: string; assignmentId?: string; db: SqlDatabase; key: string; now: number }) => SqlStatement };
    if ((candidate.__nativeWrite === true || candidate.__nativeGuard === true) && typeof candidate.withContext === 'function') {
      await flush();
      await candidate.withContext({ companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, db, key, now: Date.now() }).run();
      continue;
    }
    if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
      await flush();
      await candidate.run();
      continue;
    }
    pending.push(effect);
  }
  await flush();
  return results;
}

async function fingerprint(actor: WorkContext, operation: string, recordId: string, input: unknown): Promise<string> {
  return sha256(JSON.stringify({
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
}

/**
 * Native Commerce commit. Replay and caller guards stay in TypeScript; every
 * business effect is an owner-native statement, and the workflow receipt /
 * audit / outbox is written by the owner route under the caller key. No
 * TypeScript `executeCommand` fallback remains.
 */
export async function nativeCommerceCommandCommit<Result>(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: readonly SqlStatement[],
  scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const scoped = scope ? { ...actor, ...scope } : actor;
  const prior = await replayCommand<Result>(db, scoped, key, operation, recordId, input);
  if (prior) return prior;
  const requestHash = await fingerprint(scoped, operation, recordId, input);
  const authority = {
    role: scoped.role,
    assignmentId: scoped.assignmentId,
    iam: scoped.iam,
    ...scoped.authority,
    companyId: scoped.companyId,
    branchId: scoped.branchId,
    departmentId: scoped.departmentId,
  };
  try {
    await runEffects(db, actor, key, [
      ...workContextGuards(db, scoped, key),
      ...iamMutationGuards(db, scoped, key),
      workflowAssignmentGuard(db, scoped, key),
      ...effects,
    ]);
    await nativeCommerceCommand(
      'command.receipt',
      [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), String(version), scoped.userId, key],
      recordId,
      scoped.userId,
      key,
      scoped.companyId,
      { operation, recordId, requestHash, result: result as Record<string, unknown>, authority },
    );
  } catch (error) {
    const finance = financialConstraintError(error);
    if (finance) throw finance;
    if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
  await clearWorkflowCommandAssertions(db, key).run();
  return result;
}
