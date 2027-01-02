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
import { filesNativeCommandReceipt } from './native-files-command';
import { isOwnedTransactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

function validId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 200 && !/[\s\x00-\x1f]/.test(value);
}

async function runEffects(db: SqlDatabase, actor: WorkContext, effects: readonly unknown[]): Promise<SqlResult[]> {
  const results: SqlResult[] = [];
  const sql: SqlStatement[] = [];
  const flush = async (): Promise<void> => {
    if (sql.length) results.push(...await db.batch(sql.splice(0)));
  };
  for (const item of effects) {
    const effect = (item && typeof (item as { then?: unknown }).then === 'function' ? await item : item) as SqlStatement;
    if (!effect) continue;
    const candidate = effect as SqlStatement & {
      sql?: unknown;
      __nativeWrite?: boolean;
      __nativeGuard?: boolean;
      withContext?: (context: { now: number; db: SqlDatabase; companyId: string; userId?: string; assignmentId?: string; holdingId?: string; holdingSlug?: string }) => SqlStatement;
    };
    if ((candidate.__nativeWrite === true || candidate.__nativeGuard === true) && typeof candidate.withContext === 'function') {
      await flush();
      await candidate.withContext({ now: Date.now(), db, companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, holdingId: actor.holdingId, holdingSlug: actor.holdingSlug }).run();
      continue;
    }
    if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
      await flush();
      await candidate.run();
      continue;
    }
    sql.push(effect);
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
 * Native Files commit. Replay and caller guards stay in TypeScript; the
 * business effects are owner-native statements, and the workflow receipt /
 * audit / outbox executes in Rust under the caller Idempotency-Key. There is
 * no TypeScript `commitCommand` fallback.
 */
type NativeFilesBoundary = Readonly<{
  before?: SqlStatement[];
  after?: SqlStatement[];
  observe?: (results: SqlResult[]) => void;
}>;

export async function nativeFilesCommandCommit<Result>(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: readonly SqlStatement[],
  boundary?: NativeFilesBoundary,
  scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId' | 'holdingId' | 'holdingSlug'>,
): Promise<Result> {
  if (scope) actor = { ...actor, ...scope };
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  if (scope && (scope.holdingId === undefined) !== (scope.holdingSlug === undefined))
    throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files command scope is invalid.');
  if (!validId(actor.userId) || !validId(actor.assignmentId))
    throw new ApiError(503, 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE', 'The native Files offline actor is unavailable.');
  const prior = await replayCommand<Result>(db, actor, key, operation, recordId, input);
  if (prior) return prior;
  if (boundary?.after?.some(effect => Boolean(effect)) && !isOwnedTransactionDatabase(db))
    throw new ApiError(503, 'NATIVE_FILES_TRANSACTION_REQUIRED', 'The native Files command after-boundary requires its owner transaction.');
  const requestHash = await fingerprint(actor, operation, recordId, input);
  const authority = {
    role: actor.role,
    assignmentId: actor.assignmentId,
    iam: actor.iam,
    ...actor.authority,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
  };
  try {
    const results = await runEffects(db, actor, [
      ...(boundary?.before ?? []),
      ...workContextGuards(db, actor, key),
      ...iamMutationGuards(db, actor, key),
      workflowAssignmentGuard(db, actor, key),
      ...effects,
    ]);
    await filesNativeCommandReceipt(
      actor,
      'files_command_receipt',
      [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), String(version), actor.userId, key],
      key,
      Date.now(),
      { operation, recordId, requestHash, result: result as Record<string, unknown>, authority },
      db,
    );
    results.push(...await runEffects(db, actor, boundary?.after ?? []));
    boundary?.observe?.(results);
  } catch (error) {
    const finance = financialConstraintError(error);
    if (finance) throw finance;
    if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
  await clearWorkflowCommandAssertions(db, key).run();
  return result;
}
