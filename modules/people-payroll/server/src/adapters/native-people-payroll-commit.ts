import 'server-only';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { isTransactionalSqlDatabase, type SqlDatabase, type SqlResult, type SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { isOwnedTransactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards, workflowActiveContext, workflowActiveGrant } from '@erpx/identity-access-server/public/workflow-command-authority';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import type { CommandActor } from '@erpx/workflow-server/public/commands-contract';
import { nativePpLedger, nativePpWriteOf, withPpCallerUnit } from './native-people-payroll-command';
import { runPpEffects } from './native-people-payroll-effects';

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

const decisionEvidenceKinds = new Set([
  'wf_native_finance_book_adjustment_effects_4',
  'wf_native_finance_business_contract_effects_5',
  'wf_native_finance_business_contract_residual',
  'wf_native_finance_owner_decision_effects_6',
  'wf_native_finance_owner_decision_effects_7',
  'wf_native_inventory_counts_sources_8',
  'wf_native_inventory_transfers_sources_9',
  'wf_native_leave_review_facts_10',
  'wf_native_payroll_owner_facts_11',
  'wf_native_payroll_owner_facts_12',
  'wf_native_payroll_owner_facts_13',
  'wf_native_payroll_owner_facts_14',
  'wf_native_payroll_owner_facts_15',
  'wf_native_payroll_owner_facts_16',
  'wf_native_payroll_statutory_decision_effects_17',
  'wf_native_people_evaluation_facts_18',
]);

const isDecisionEvidence = (effect: SqlStatement): boolean => {
  const candidate = effect as SqlStatement & { __nativeWrite?: unknown; kind?: unknown };
  return candidate.__nativeWrite === true && typeof candidate.kind === 'string' && decisionEvidenceKinds.has(candidate.kind);
};

async function withPpUnit<Result>(database: SqlDatabase, run: (unit: SqlDatabase) => Promise<Result>): Promise<Result> {
  if (isTransactionalSqlDatabase(database) && !isOwnedTransactionDatabase(database))
    return database.transaction(unit => run(unit));
  return run(database);
}

/**
 * Ledger-preserving native commit for owner-authored people-payroll writes.
 * Replay and every caller-unit guard stay in TypeScript. The fixed owner
 * statements (a single statement or a bounded ordered family) and the
 * receipt/audit/outbox ledger run in Rust on the caller's serializable unit.
 * No TypeScript writer and no fallback remain at the call site.
 */
export async function nativePpCommit<Result>(
  database: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  id: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>,
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(database, actor, key, operation, id, input);
  if (prior) return prior;
  const requestHash = await sha256(JSON.stringify({
    actor: actor.userId,
    assignment: actor.assignmentId,
    role: actor.role,
    authority: actor.authority,
    company: actor.companyId,
    branch: actor.branchId,
    department: actor.departmentId,
    operation,
    recordId: id,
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
  return withPpUnit(database, unit => withPpCallerUnit(unit, false, async () => {
    const prepared = await prepareOwnerCommandStatements(unit, actor, key, operation, input, id, version, effects);
    const lastWrite = prepared.reduce((found, effect, index) => nativePpWriteOf(effect) !== null ? index : found, -1);
    if (lastWrite < 0)
      throw new ApiError(503, 'NATIVE_PEOPLE_PAYROLL_WRITE_REQUIRED', 'One native payroll write is required for this command.');
    const deferred = prepared.filter(isDecisionEvidence);
    const before = prepared.slice(0, lastWrite + 1).filter(effect => !isDecisionEvidence(effect));
    const after = [...prepared.slice(lastWrite + 1).filter(effect => !isDecisionEvidence(effect)), ...deferred];
    try {
      await runPpEffects(unit, actor, [
        ...workContextGuards(unit, actor, key),
        ...iamMutationGuards(unit, actor, key),
        workflowAssignmentGuard(unit, actor, key),
        ...before,
      ]);
      await nativePpLedger(
        actor,
        actor.companyId,
        [operation, id, requestHash, JSON.stringify(result), JSON.stringify(authority), String(version), actor.userId, key],
        key,
        Date.now(),
        { operation, recordId: id, requestHash, result, authority },
      );
      if (after.length) await runPpEffects(unit, actor, after);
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
        const committed = await replayCommand<Result>(database, actor, key, operation, id, input);
        if (committed) return committed;
      } catch (inspection) {
        if ((inspection as { code?: unknown }).code !== '25P02') throw inspection;
      }
      throw financialConstraintError(error) ?? error;
    }
    await clearWorkflowCommandAssertions(database, key).run();
    return result;
  }));
}

/** Effects appended or withheld around the fixed guard/effect envelope. */
type NativePpLedgerBoundary = Readonly<{
  before?: SqlStatement[];
  after?: SqlStatement[];
  observe?: (results: SqlResult[]) => void;
}>;

/**
 * Ledger-preserving native commit for cross-owner people-payroll effects.
 * Replay, caller-unit guards and every business effect stay in TypeScript in
 * their original order. The workflow receipt/audit/outbox is then planned by
 * the mounted people-payroll axum ledger route and executed on the caller's
 * already-open unit under the caller Idempotency-Key with the operation,
 * fingerprint, result and authority envelope, so a failing effect rolls the
 * receipt back with it. No TypeScript ledger writer and no fallback exist; a
 * missing transport fails closed.
 */
export async function nativePpLedgerCommit<Result>(
  database: SqlDatabase,
  actor: CommandActor,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[],
  scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>,
  boundary?: NativePpLedgerBoundary,
  now: number = Date.now(),
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(database, actor, key, operation, recordId, input);
  if (prior) return prior;
  // Matches the workflow fingerprint byte-for-byte so replay verifies the same hash.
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
    await withPpUnit(database, unit => withPpCallerUnit(unit, false, async () => {
      const prepared = await prepareOwnerCommandStatements(unit, actor, key, operation, input, recordId, version, effects);
      const deferred = prepared.filter(isDecisionEvidence);
      const results = await runPpEffects(unit, actor, [
        ...(boundary?.before ?? []),
        ...workContextGuards(unit, actor, key),
        ...iamMutationGuards(unit, actor, key),
        workflowAssignmentGuard(unit, actor, key),
        ...prepared.filter((effect) => !isDecisionEvidence(effect)),
        ...(boundary?.after ?? []),
      ]);
      await nativePpLedger(
        actor as WorkContext,
        actor.companyId,
        [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), String(version), actor.userId, key],
        key,
        now,
        { operation, recordId, requestHash, result, authority },
      );
      if (deferred.length) await runPpEffects(unit, actor, deferred);
      boundary?.observe?.(results);
    }));
  } catch (error) {
    // Serialization failures belong to the owning transaction's retry loop.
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
    const finance = financialConstraintError(error);
    if (finance) throw finance;
    if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
  await clearWorkflowCommandAssertions(database, key).run();
  return result;
}
