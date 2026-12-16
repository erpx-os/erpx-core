import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import 'server-only';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards, workflowActiveContext, workflowActiveGrant } from '@erpx/identity-access-server/public/workflow-command-authority';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { PROCUREMENT_NATIVECommand, nativeProcurementWriteOf, type NativeProcurementFollowup, type NativeProcurementReceiptEnvelope, type NativeProcurementWrite } from '@erpx/procurement-ui/public/native/native-procurement-command';

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

/**
 * Ledger-preserving native commit for owner-authored Procurement writes.
 * Replay and every caller-unit guard stay in TypeScript. The owner statements
 * (a single statement or a bounded ordered family) and the receipt/audit/outbox
 * ledger run in Rust on the owner unit. No TypeScript writer and no fallback
 * remain at the call site.
 */
export async function nativeProcurementCommit<Result>(
  database: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(database, actor, key, operation, recordId, input);
  if (prior) return prior;
  const prepared = await prepareOwnerCommandStatements(database, actor, key, operation, input, recordId, version, effects);
  // Guards and other owners' native effects stay on the caller unit in their
  // original order. Only the Procurement-owned write family crosses to Rust.
  const writes: NativeProcurementWrite[] = [];
  const callerEffects: SqlStatement[] = [];
  for (const effect of prepared) {
    const write = nativeProcurementWriteOf(effect);
    if (write) writes.push(write);
    else callerEffects.push(effect);
  }
  if (!writes.length)
    throw new ApiError(503, 'NATIVE_PROCUREMENT_WRITE_REQUIRED', 'One native Procurement write is required for this command.');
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
  const receipt: NativeProcurementReceiptEnvelope = { operation, recordId, requestHash, result, authority };
  try {
    await executeWithNativeEffects(database, [
      ...workContextGuards(database, actor, key),
      ...iamMutationGuards(database, actor, key),
      workflowAssignmentGuard(database, actor, key),
      ...callerEffects,
    ], {db:database,companyId:actor.companyId,key,now:Date.now()});
  } catch (error) {
    throw financialConstraintError(error) ?? error;
  }
  const followups: NativeProcurementFollowup[] = writes.slice(1).map(write => ({ kind: write.kind, values: write.values }));
  try {
    await PROCUREMENT_NATIVECommand(
      actor,
      writes[0]!.kind,
      writes[0]!.values.slice(),
      key,
      Date.now(),
      receipt,
      followups,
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
          throw new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
        if (!(await workflowActiveGrant(database, actor, Date.now())))
          throw new BusinessRuleError(409, 'WORK_ROLE_UNAVAILABLE', 'Your selected assignment is no longer valid. Choose a work role again.');
      }
      const committed = await replayCommand<Result>(database, actor, key, operation, recordId, input);
      if (committed) return committed;
    } catch (inspection) {
      if ((inspection as { code?: unknown }).code !== '25P02') throw inspection;
    }
    throw financialConstraintError(error) ?? error;
  }
  await clearWorkflowCommandAssertions(database, key).run();
  return result;
}
