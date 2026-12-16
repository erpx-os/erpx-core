import 'server-only';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import {
  createWorkflowCommandGuards,
  workflowActiveContext,
  workflowActiveGrant,
} from '@erpx/identity-access-server/public/workflow-command-authority';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import {
  financialConstraintError,
  workContextGuards,
} from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { executeWithNativeEffects } from '@erpx/workflow-server/public/native-workflow-evidence';
import { nativeOwnerWrite } from './native-owner-write';

/**
 * Ledger-preserving native commit for Work calendar commands. Replay and every
 * caller-unit guard stay in TypeScript. The fixed owner statement family and
 * the command-level receipt/audit/outbox ledger execute in Rust on the caller's
 * owner unit through the one Work owner-write route. No TypeScript writer and
 * no fallback remain at the call site.
 */
const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

const COMMAND_RECEIPT_KIND = 'wp_cal_command_receipt';

async function commandFingerprint(
  actor: WorkContext,
  operation: string,
  recordId: string,
  input: unknown,
): Promise<string> {
  return sha256(
    JSON.stringify({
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
    }),
  );
}

export async function nativeWorkCommandCommit<Result>(
  database: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[] = [],
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(
      422,
      'COMMAND_KEY_REQUIRED',
      'Use a valid Idempotency-Key for this action.',
    );
  const prior = await replayCommand<Result>(database, actor, key, operation, recordId, input);
  if (prior) return prior;
  const prepared = await prepareOwnerCommandStatements(
    database,
    actor,
    key,
    operation,
    input,
    recordId,
    version,
    effects,
  );
  const requestHash = await commandFingerprint(actor, operation, recordId, input);
  const authority = {
    role: actor.role,
    assignmentId: actor.assignmentId,
    iam: actor.iam,
    ...actor.authority,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
  };
  const now = Date.now();
  try {
    const guards = [
      ...workContextGuards(database, actor, key),
      ...iamMutationGuards(database, actor, key),
      workflowAssignmentGuard(database, actor, key),
      ...prepared,
    ];
    await executeWithNativeEffects(database, guards, {
      now,
      db: database,
      companyId: actor.companyId,
      key,
    });
  } catch (error) {
    throw financialConstraintError(error) ?? error;
  }
  const values: unknown[] = [
    actor.userId,
    operation,
    recordId,
    requestHash,
    JSON.stringify(result),
    JSON.stringify(authority),
    version,
    actor.assignmentId,
  ];
  try {
    await nativeOwnerWrite(
      COMMAND_RECEIPT_KIND,
      values,
      key,
      { companyId: actor.companyId, now },
    );
  } catch (error) {
    if (['40001', '40P01'].includes((error as { code?: unknown }).code as string)) throw error;
    try {
      if (actor.authority) {
        const active = await workflowActiveContext(database, actor);
        if (
          !active ||
          active.revision !== actor.authority.revision ||
          active.assignment_id !== actor.assignmentId ||
          active.assignment_version !== actor.authority.assignmentVersion
        )
          throw new BusinessRuleError(
            409,
            'WORK_CONTEXT_CHANGED',
            'Your work role changed. Reload and review before submitting.',
          );
        if (!(await workflowActiveGrant(database, actor, Date.now())))
          throw new BusinessRuleError(
            409,
            'WORK_ROLE_UNAVAILABLE',
            'Your selected assignment is no longer valid. Choose a work role again.',
          );
      }
      const committed = await replayCommand<Result>(
        database,
        actor,
        key,
        operation,
        recordId,
        input,
      );
      if (committed) return committed;
    } catch (inspection) {
      if ((inspection as { code?: unknown }).code !== '25P02') throw inspection;
    }
    throw financialConstraintError(error) ?? error;
  }
  await clearWorkflowCommandAssertions(database, key).run();
  return result;
}
