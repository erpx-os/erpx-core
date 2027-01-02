import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import {
  createWorkflowCommandGuards,
  workflowActiveContext,
  workflowActiveGrant,
} from '@erpx/identity-access-server/public/workflow-command-authority';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import type { CommandActor } from '@erpx/workflow-server/public/native/commands';
import { isNativeOwnerWriteNoop, nativeOwnerWrite } from './native-owner-write';

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

const errorCode = (error: unknown): string | undefined =>
  error && typeof error === 'object' ? (error as { code?: unknown }).code as string | undefined : undefined;

/**
 * Execute caller-unit guards and owner-planned native locks in array order.
 * Pending SQL statements are flushed before each already-planned native effect,
 * so locks keep their position and every effect still runs on the caller's unit.
 */
async function runGuardEffects(
  database: SqlDatabase,
  effects: SqlStatement[],
  actor: WorkContext,
  key: string,
): Promise<void> {
  const pending: SqlStatement[] = [];
  const flush = async () => {
    if (pending.length) await database.batch(pending.splice(0));
  };
  for (const effect of effects) {
    const candidate = effect as SqlStatement & {
      __nativeWrite?: boolean;
      __nativeGuard?: boolean;
      withContext?: (context: { companyId: string; userId: string; assignmentId: string; db: SqlDatabase; key: string; now: number }) => SqlStatement;
    };
    if (
      (candidate.__nativeWrite === true || candidate.__nativeGuard === true) &&
      typeof candidate.withContext === 'function'
    ) {
      await flush();
      await candidate.withContext({ companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, db: database, key, now: Date.now() }).run();
    } else pending.push(effect);
  }
  await flush();
}

/**
 * Native Agent commit. The owner's business statements have already executed in
 * Rust as their own native kinds; replay and every caller-unit guard stay here.
 * The workflow receipt/audit/outbox ledger is written by the owner crate in the
 * same Rust transaction and on the same command key. No TypeScript writer or
 * `executeCommand` fallback remains at the call site.
 */
export async function nativeAgentCommit<Result>(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  scope?: Pick<CommandActor, 'companyId' | 'branchId' | 'departmentId'>,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');

  const prior = await replayCommand<Result>(db, actor, key, operation, recordId, input);
  if (prior) return prior;

  const prepared = await prepareOwnerCommandStatements(db, actor, key, operation, input, recordId, version, effects);
  const guards = prepared.filter(effect => !isNativeOwnerWriteNoop(effect));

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
    ...scope,
  };

  try {
    await runGuardEffects(db, [
      ...workContextGuards(db, actor, key),
      ...iamMutationGuards(db, actor, key),
      workflowAssignmentGuard(db, actor, key),
      ...guards,
    ], actor, key);
  } catch (error) {
    throw financialConstraintError(error) ?? error;
  }

  try {
    await nativeOwnerWrite(
      'ag_workflow_commit',
      [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), actor.userId, actor.assignmentId],
      key,
      { companyId: actor.companyId, now: Date.now() },
      db,
    );
  } catch (error) {
    const code = errorCode(error);
    if (code === '40001' || code === '40P01') throw error;
    try {
      if (actor.authority) {
        const active = await workflowActiveContext(db, actor);
        if (
          !active ||
          active.revision !== actor.authority.revision ||
          active.assignment_id !== actor.assignmentId ||
          active.assignment_version !== actor.authority.assignmentVersion
        )
          throw new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before continuing.');
        if (!(await workflowActiveGrant(db, actor, Date.now())))
          throw new BusinessRuleError(409, 'WORK_ROLE_UNAVAILABLE', 'Your selected assignment is no longer valid. Choose a work role again.');
      }
      const committed = await replayCommand<Result>(db, actor, key, operation, recordId, input);
      if (committed) return committed;
    } catch (inspection) {
      if (errorCode(inspection) !== '25P02') throw inspection;
    }
    throw financialConstraintError(error) ?? error;
  }
  await clearWorkflowCommandAssertions(db, key).run();
  return result;
}


