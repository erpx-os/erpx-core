import 'server-only';
import type { CommandActor } from '@erpx/workflow-server/public/commands-contract';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards, workflowActiveContext, workflowActiveGrant } from '@erpx/identity-access-server/public/workflow-command-authority';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { nativeManufacturingOwnerWrite } from './native-owner-write';

const { workflowWorkContextGuards, workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

type NativeManufacturingBoundary = Readonly<{
  before?: SqlStatement[];
  after?: SqlStatement[];
  native?: (effect: SqlStatement) => boolean;
  flush?: (effects: SqlStatement[]) => Promise<SqlStatement[]>;
  companyId?: string;
}>;

/**
 * Native-first commit for the Manufacturing production and accounting command
 * families. Replay fingerprinting and the work-context / IAM / assignment
 * guards stay on the caller's unit. Every business write effect is a typed
 * native owner-write marker: `flush` sends it to the owner axum route, which
 * executes the write and its receipt / audit / outbox ledger in one Rust
 * transaction on the owner unit. No workflow ledger statement is produced and
 * `executeCommand` is not used.
 */
export async function nativeManufacturingCommit<Result>(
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
  boundary?: NativeManufacturingBoundary,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(db, actor, key, operation, recordId, input);
  if (prior) return prior;
  const prepared = await prepareOwnerCommandStatements(db, actor, key, operation, input, recordId, version, effects);
  try {
    await flushEffects(db, [
      ...(boundary?.before ?? []),
      ...workflowWorkContextGuards(db, actor, key),
      ...iamMutationGuards(db, actor, key),
      workflowAssignmentGuard(db, actor, key),
    ], boundary);
  } catch (error) {
    throw financialConstraintError(error) ?? error;
  }
  try {
    await flushEffects(db, [...prepared, ...(boundary?.after ?? [])], boundary);
    // Business effects executed as owner-native kinds. Write the caller's
    // workflow-compatible ledger next, under the same Idempotency-Key, so the
    // retained TypeScript replay verifies the exact fingerprint.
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
      companyId: eventScope.companyId,
      branchId: eventScope.branchId,
      departmentId: eventScope.departmentId,
    };
    await nativeManufacturingOwnerWrite(
      'manufacturing.command-receipt',
      [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), actor.assignmentId],
      recordId,
      actor.userId,
      key,
      actor.companyId,
    );
  } catch (error) {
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

/** Await deferred effects, flush owner-native write markers through Rust and
 * batch the remaining caller-unit statements in their original order. */
async function flushEffects(db: SqlDatabase, effects: readonly SqlStatement[], boundary?: NativeManufacturingBoundary): Promise<void> {
  let pending: SqlStatement[] = [];
  let natives: SqlStatement[] = [];
  const flushPending = async (): Promise<void> => {
    if (!pending.length) return;
    const sql: SqlStatement[] = [];
    for (const item of pending) {
      const effect = (item && typeof (item as { then?: unknown }).then === 'function' ? await item : item) as SqlStatement;
      if (!effect) continue;
      const candidate = effect as SqlStatement & { sql?: unknown };
      if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
        await candidate.run();
        continue;
      }
      sql.push(effect);
    }
    if (sql.length) await db.batch(sql);
    pending = [];
  };
  const flushNatives = async (): Promise<void> => {
    if (!natives.length) return;
    await flushPending();
    if (boundary?.flush) await boundary.flush(natives);
    natives = [];
  };
  for (const effect of effects) {
    if (boundary?.native?.(effect) && boundary.flush) natives.push(effect);
    else {
      await flushNatives();
      pending.push(effect);
    }
  }
  await flushNatives();
  await flushPending();
}
