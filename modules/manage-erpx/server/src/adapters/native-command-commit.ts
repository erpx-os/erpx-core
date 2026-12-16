import 'server-only';
import type { CommandActor } from '@erpx/workflow-server/public/commands-contract';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import { nativeOwnerWrite } from './native-owner-write';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards, workflowActiveContext, workflowActiveGrant } from '@erpx/identity-access-server/public/workflow-command-authority';
import { assertion } from '@erpx/workflow-server/public/command-assertions';

const { workflowWorkContextGuards, workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

/**
 * Native-first commit for the remaining Manage ERPX owner command families.
 *
 * The replay fingerprint check and the work-context / IAM / assignment guards
 * stay in TypeScript on the caller's unit. The owner business write and its
 * receipt / audit / outbox ledger are executed in Rust by the owner axum
 * owner-write route when the prepared effects flush: every write effect is a
 * typed native owner statement, never TypeScript INSERT/UPDATE/DELETE SQL. No
 * workflow ledger statement is prepared here and `executeCommand` is not used.
 */
export async function nativeManageCommit<Result>(
  db: SqlDatabase,
  actor: CommandActor,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  eventScope: Pick<CommandActor, 'companyId' | 'branchId' | 'departmentId'> = actor,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  void eventScope;
  const prior = await replayCommand<Result>(db, actor, key, operation, recordId, input);
  if (prior) return prior;
  const requestHash = await sha256(JSON.stringify({actor: actor.userId, assignment: actor.assignmentId, role: actor.role, authority: actor.authority, company: actor.companyId, branch: actor.branchId, department: actor.departmentId, operation, recordId, input}));
  const authority = {role: actor.role, assignmentId: actor.assignmentId, iam: actor.iam, ...actor.authority, companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId};
  const prepared = await prepareOwnerCommandStatements(db, actor, key, operation, input, recordId, version, effects);
  try {
    await flushEffects(db, [
      ...workflowWorkContextGuards(db, actor, key),
      ...iamMutationGuards(db, actor, key),
      workflowAssignmentGuard(db, actor, key),
    ]);
  } catch (error) {
    throw financialConstraintError(error) ?? error;
  }
  try {
    await flushEffects(db, prepared);
    // The business effects above already executed as native owner kinds. This
    // owner command writes the caller receipt/audit/outbox under the same
    // Idempotency-Key in one Rust unit so replay reads the exact fingerprint.
    await nativeOwnerWrite(
      'me_command_receipt',
      [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), actor.userId, actor.assignmentId],
      key,
      { companyId: actor.companyId, now: Date.now() },
      db,
    );
  } catch (error) {
    // A serialisation retry is owned by the caller's transaction handoff.
    if (['40001', '40P01'].includes((error as { code?: string }).code ?? '')) throw error;
    try {
      if (actor.authority) {
        const active = await workflowActiveContext(db, actor);
        if (!active || active.revision !== actor.authority.revision || active.assignment_id !== actor.assignmentId || active.assignment_version !== actor.authority.assignmentVersion)
          throw new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
        if (!await workflowActiveGrant(db, actor, Date.now()))
          throw new BusinessRuleError(409, 'WORK_ROLE_UNAVAILABLE', 'Your selected assignment is no longer valid. Choose a work role again.');
      }
      const committed = await replayCommand<Result>(db, actor, key, operation, recordId, input);
      if (committed) return committed;
    } catch (inspection) {
      if ((inspection as { code?: string }).code !== '25P02') throw inspection;
    }
    throw financialConstraintError(error) ?? error;
  }
  const clear = await nativeClearCommandAssertions(db, actor.companyId, key);
  await clear.run();
  return result;
}

/** Resolve awaited effects and statements whose own terminal method executes
 * on the caller's unit before batching the remaining SQL. */
async function flushEffects(db: SqlDatabase, effects: readonly SqlStatement[]): Promise<SqlResult[]> {
  const results: SqlResult[] = [];
  const sql: SqlStatement[] = [];
  for (const item of effects) {
    const effect = (item && typeof (item as { then?: unknown }).then === 'function' ? await item : item) as SqlStatement;
    if (!effect) continue;
    const candidate = effect as SqlStatement & { sql?: unknown };
    if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
      await candidate.run();
      continue;
    }
    sql.push(effect);
  }
  if (sql.length) results.push(...await db.batch(sql));
  return results;
}
