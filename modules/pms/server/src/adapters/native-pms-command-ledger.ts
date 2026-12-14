import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import {
  createWorkflowCommandGuards,
  workflowActiveContext,
  workflowActiveGrant,
} from '@erpx/identity-access-server/public/workflow-command-authority';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import { nativePmsConfiguration, NativePmsError } from '@erpx/pms-ui/public/native-pms';
import type { NativePmsOwnerWrite } from '@erpx/pms-ui/public/native/native-pms-owner-write';

type Scope = { companyId: string; branchId: string | null; departmentId: null };
type NativeWrite = SqlStatement & { __nativeWrite?: true; withContext(context: Record<string, unknown>): NativeWrite; run<T>(): Promise<unknown> };

const { workflowWorkContextGuards, workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

function isNativeWrite(value: unknown): value is NativeWrite {
  return !!value && typeof value === 'object' && (value as NativeWrite).__nativeWrite === true;
}

/** Guards stay on the caller's unit; native assertion descriptors resolve to
 * owner SQL and execute there, plain statements run on the open transaction. */
async function runGuards(db: SqlDatabase, actor: WorkContext, key: string, guards: readonly SqlStatement[]): Promise<void> {
  const natives = guards.filter(isNativeWrite);
  const plain = guards.filter(guard => !isNativeWrite(guard));
  for (const guard of natives) {
    await guard
      .withContext({ db, companyId: actor.companyId, key, now: Date.now() })
      .run();
  }
  if (plain.length) await db.batch([...plain]);
}

/** Exact workflow fingerprint: the Rust ledger stores this hash so the retained
 * TypeScript replay can verify an identical request before returning a result. */
function fingerprint(actor: WorkContext, operation: string, recordId: string, input: unknown): string {
  return createHash('sha256')
    .update(JSON.stringify({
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
    }))
    .digest('hex');
}

function authority(actor: WorkContext, scope: Scope): Record<string, unknown> {
  return {
    role: actor.role,
    assignmentId: actor.assignmentId,
    iam: actor.iam,
    ...actor.authority,
    companyId: scope.companyId,
    branchId: scope.branchId,
    departmentId: scope.departmentId,
  };
}

function failure(status: number, code: string, message: string): ApiError {
  return new ApiError(status, code, message);
}

/**
 * Replace the workflow TS command orchestrator for PMS.
 *
 * Business writes execute on the native PMS owner-write route; the command
 * receipt/audit/outbox now execute in Rust on the native PMS command-ledger
 * route. This adapter keeps only replay, guard preparation and transport; a
 * missing native configuration fails closed with no TS write fallback.
 */
export async function nativePmsExecuteCommand<Result extends object>(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: readonly unknown[],
  scope?: Scope,
): Promise<Result> {
  // Replay is owner-facing and stays in TypeScript; the Rust ledger writes the
  // receipt this read observes.
  const prior = await replayCommand<Result>(db, actor, key, operation, recordId, input);
  if (prior) return prior;

  const eventScope = scope ?? { companyId: actor.companyId, branchId: actor.branchId ?? null, departmentId: null };
  const requestHash = fingerprint(actor, operation, recordId, input);
  const siteGuards: SqlStatement[] = [];
  // Owner writes are deferred descriptors: the caller's guards must run first,
  // and no business statement may execute before them.
  const writes: NativePmsOwnerWrite[] = [];
  for (const effect of effects) {
    if (effect && (effect as NativePmsOwnerWrite).__pmsOwnerWrite === true) {
      writes.push(effect as NativePmsOwnerWrite);
    } else if (effect && typeof (effect as Promise<unknown>).then === 'function') {
      await effect;
    } else {
      siteGuards.push(effect as SqlStatement);
    }
  }

  try {
    await runGuards(db, actor, key, [
      ...workflowWorkContextGuards(db, actor, key),
      ...iamMutationGuards(db, actor, key),
      workflowAssignmentGuard(db, actor, key),
      ...siteGuards,
    ]);
    for (const write of writes) await write.run();

    const raw = process.env.ERPX_NATIVE_PMS_CONFIG;
    if (raw === undefined)
      throw new NativePmsError('NATIVE_PMS_UNAVAILABLE', 503, 'The native Hotel command service is unavailable.');
    const config = nativePmsConfiguration(raw);
    const target = config.holdings.find(h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId);
    if (!target)
      throw new NativePmsError('NATIVE_PMS_AUTHORITY_INVALID', 403, 'This Holding is not registered for native command writes.');
    const token = authority(actor, eventScope);
    let response: Response;
    try {
      response = await fetch(`${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/pms/command-ledger`, {
        method: 'POST',
        headers: {
          'content-type': 'application/json',
          'idempotency-key': key,
          host: new URL(target.origin).host,
          origin: target.origin,
          'x-erpx-context-company': actor.companyId,
          'x-erpx-actor-user': actor.userId,
          'x-erpx-context-assignment': actor.assignmentId,
          'x-erpx-authority-json': JSON.stringify(token),
        },
        body: JSON.stringify({
          key,
          operation,
          recordId,
          requestHash,
          version,
          result,
          state: typeof result === 'object' && result !== null
            ? (result as Record<string, unknown>).state ?? (result as Record<string, unknown>).status ?? null
            : null,
          userId: actor.userId,
          assignmentId: actor.assignmentId,
          companyId: actor.companyId,
          authority: token,
          scope: eventScope,
          now: Date.now(),
        }),
        cache: 'no-store',
        signal: AbortSignal.timeout(config.timeoutMs),
      });
    } catch {
      throw new NativePmsError('NATIVE_PMS_UNAVAILABLE', 503, 'The native Hotel command service is unavailable.');
    }
    const payload = (await response.json().catch(() => null)) as
      | { data?: Result; error?: { code?: string; message?: string } }
      | null;
    if (!response.ok || !payload?.data)
      throw failure(response.status, payload?.error?.code ?? 'NATIVE_PMS_COMMAND_FAILED', payload?.error?.message ?? 'The native Hotel command failed.');

    await runGuards(db, actor, key, [await nativeClearCommandAssertions(db, actor.companyId, key)]);
    return payload.data;
  } catch (error) {
    const code = (error as { code?: string }).code ?? '';
    if (['40001', '40P01'].includes(code))
      throw failure(409, 'PMS_RETRYABLE_CONFLICT', 'Concurrent hotel work did not commit. Retry with the same Idempotency-Key.');
    if (actor.authority) {
      try {
        const active = await workflowActiveContext(db, actor);
        if (!active || active.revision !== actor.authority.revision || active.assignment_id !== actor.assignmentId || active.assignment_version !== actor.authority.assignmentVersion)
          throw failure(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before retrying.');
        if (!await workflowActiveGrant(db, actor, Date.now()))
          throw failure(409, 'WORK_ROLE_UNAVAILABLE', 'Your selected assignment is no longer valid. Choose a work role again.');
        const committed = await replayCommand<Result>(db, actor, key, operation, recordId, input);
        if (committed) return committed;
      } catch (inspection) {
        if ((inspection as { code?: string }).code !== '25P02') throw inspection;
      }
    }
    const financeFailure = financialConstraintError(error);
    if (financeFailure) throw financeFailure;
    if (/constraint|UNIQUE/i.test(String(error))) {
      const conflict = failure(409, 'CONFLICT', 'The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');
      conflict.cause = error;
      throw conflict;
    }
    throw error;
  }
}
