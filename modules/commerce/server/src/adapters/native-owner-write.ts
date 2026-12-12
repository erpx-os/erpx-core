import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards, workflowActiveContext, workflowActiveGrant } from '@erpx/identity-access-server/public/workflow-command-authority';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { executeWithNativeEffects } from '@erpx/workflow-server/public/native-workflow-evidence';

/** Thin fail-closed transport to the single native Commerce owner axum router.
 * `values` is a positional data array, never SQL text. */
type NativeConfig = Readonly<{ base: string; host: string; holdingSlug: string; origin: string; timeoutMs: number }>;
function config(): NativeConfig {
  const raw = process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  if (raw === undefined) throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_UNAVAILABLE', 503, 'The native Commerce service is not configured.');
  let value: { privateBaseUrl?: unknown; host?: unknown; holdingSlug?: unknown; origin?: unknown; timeoutMs?: unknown };
  try { value = JSON.parse(raw) as typeof value; } catch { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_CONFIG_INVALID', 503, 'The native Commerce transport is misconfigured.'); }
  let base: URL, origin: URL;
  try { base = new URL(String(value.privateBaseUrl)); origin = new URL(String(value.origin)); }
  catch { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_CONFIG_INVALID', 503, 'The native Commerce transport is misconfigured.'); }
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || origin.protocol !== 'https:' ||
      typeof value.host !== 'string' || value.host !== origin.host ||
      typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) ||
      !Number.isInteger(value.timeoutMs) || (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30000)
    throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_CONFIG_INVALID', 503, 'The native Commerce transport is misconfigured.');
  return { base: base.origin, host: value.host, holdingSlug: value.holdingSlug, origin: origin.origin, timeoutMs: value.timeoutMs as number };
}
export class NativeCommerceOwnerWriteError extends Error {
  readonly code: string; readonly status: number;
  constructor(code: string, status: number, message: string) { super(message); this.name = 'NativeCommerceOwnerWriteError'; this.code = code; this.status = status; }
}
const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
type CommerceOwnerWriteKind =
  | 'settings.initialize' | 'billing-test.document' | 'billing-test.entry' | 'billing-test.line' | 'billing-test.document-status'
  | 'supplier.fulfillment-version' | 'supplier.order-version' | 'supplier.fulfillment-links'
  | 'mfg-existing-posting-confirmation' | 'goods-carrying' | 'order.posted-revision'
  | 'order.version-bump' | 'order.create' | 'order.lines-create' | 'order.transition' | 'order.convert'
  | 'order.lines-convert' | 'order.update-parties' | 'order.lines-delete'
  | 'return.create' | 'return.line' | 'return.lot-allocation' | 'return.reject'
  | 'return.stock-move' | 'return.approve' | 'return.post'
  | 'fulfillment.version-guarded' | 'fulfillment.invoice-link'
  | 'product.create' | 'product.update'
  | 'command.receipt';

/** Post with an explicit Host header; fetch forbids overriding Host. */
function post(
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = httpRequest(
      url,
      {
        method: 'POST',
        agent,
        headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
        signal: AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
      incoming => {
        const chunks: Buffer[] = [];
        incoming.on('data', chunk => chunks.push(Buffer.from(chunk)));
        incoming.on('end', () => {
          agent.destroy();
          const text = Buffer.concat(chunks).toString('utf8');
          let value: unknown = null;
          try { value = text ? JSON.parse(text) : null; } catch { value = null; }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => { agent.destroy(); reject(error); });
      },
    );
    outgoing.on('error', error => { agent.destroy(); reject(error); });
    outgoing.end(body);
  });
}

/** Workflow-compatible receipt envelope. The kind still selects the owner SQL;
 * these fields move the caller's operation, fingerprint, result and authority
 * into the same native ledger unit so replay returns the exact result. */
type CommerceReceiptEnvelope = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: Record<string, unknown>;
  authority: Record<string, unknown>;
}>;

/** Strict bounds mirroring the Rust owner-write envelope parser. */
function envelope(value: CommerceReceiptEnvelope): Record<string, unknown> {
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(value.operation) ||
    typeof value.recordId !== 'string' || !value.recordId.trim() || Buffer.byteLength(value.recordId, 'utf8') > 200 || /[\u0000-\u001f\u007f]/.test(value.recordId) ||
    !/^[0-9a-f]{64}$/.test(value.requestHash) ||
    !isRecord(value.result) || Buffer.byteLength(JSON.stringify(value.result), 'utf8') > 64 * 1024 ||
    !isRecord(value.authority) || Buffer.byteLength(JSON.stringify(value.authority), 'utf8') > 16 * 1024
  )
    throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_INVALID', 503, 'The Commerce receipt envelope is invalid.');
  return {
    operation: value.operation, recordId: value.recordId, requestHash: value.requestHash,
    result: value.result, authority: value.authority,
  };
}

async function ownerWrite(
  body: string, actorId: string, idempotencyKey: string, receipt: boolean,
): Promise<{ id: string; kind: string } | Record<string, unknown>> {
  const cfg = config();
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(cfg.holdingSlug)}/commerce/owner-write`, cfg.base),
      {
        host: cfg.host, origin: cfg.origin, accept: 'application/json', 'content-type': 'application/json',
        'idempotency-key': idempotencyKey, 'x-erpx-context-user': actorId,
      },
      body,
      cfg.timeoutMs,
    );
  } catch { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_UNAVAILABLE', 503, 'The native Commerce service is unavailable.'); }
  const value: unknown = response.value;
  if (response.status !== 200) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommerceOwnerWriteError(typeof error.code === 'string' ? error.code : 'COMMERCE_OWNER_WRITE_FAILED', response.status, typeof error.message === 'string' ? error.message : 'The Commerce write could not be completed.');
  }
  if (!isRecord(value) || !isRecord(value.data) || typeof value.data.id !== 'string' ||
      Buffer.byteLength(JSON.stringify(value.data), 'utf8') > 64 * 1024 ||
      (!receipt && typeof value.data.kind !== 'string'))
    throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_RESPONSE_INVALID', 503, 'The native Commerce acknowledgement was invalid.');
  return receipt ? value.data : { id: value.data.id, kind: value.data.kind as string };
}

export async function nativeCommerceOwnerWrite(
  kind: CommerceOwnerWriteKind, values: readonly unknown[], recordId: string,
  actorId: string, idempotencyKey: string, companyId?: string,
): Promise<{ id: string; kind: string }> {
  const body = JSON.stringify({ kind, values, recordId, companyId: companyId ?? recordId });
  return (await ownerWrite(body, actorId, idempotencyKey, false)) as { id: string; kind: string };
}

/** Ledger-preserving variant: one owner write carries the workflow receipt.
 * No TypeScript receipt writer or fallback remains at the call site. */
export async function nativeCommerceCommand(
  kind: CommerceOwnerWriteKind, values: readonly unknown[], recordId: string,
  actorId: string, idempotencyKey: string, companyId: string,
  receipt: CommerceReceiptEnvelope,
): Promise<Record<string, unknown>> {
  const body = JSON.stringify({
    kind, values, recordId, companyId, ...envelope(receipt),
  });
  return (await ownerWrite(body, actorId, idempotencyKey, true)) as Record<string, unknown>;
}


/**
 * A caller-transaction-compatible statement whose `run()` performs the write
 * through the native axum command route. It carries NO SQL text (no JSON SQL
 * mirror and no TS fallback): the owner crate owns every write statement.
 * `database.batch([...])` calls run(), so staged cross-owner writes keep their
 * synchronous statement contract while the actual write executes in Rust.
 */
export function nativeOwnerStatement(
  kind: CommerceOwnerWriteKind,
  values: readonly unknown[],
  recordId: string,
  actorId: string,
  idempotencyKey: string,
  companyId?: string,
): SqlStatement {
  const statement: SqlStatement = {
    bind() { return statement; },
    async run<T>(): Promise<SqlResult<T>> {
      await nativeCommerceOwnerWrite(kind, values, recordId, actorId, idempotencyKey, companyId);
      return { results: [], success: true, meta: { changes: 1, duration: 0 } };
    },
    async first<T>(): Promise<T | null> { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_READ_UNSUPPORTED', 503, 'This native statement is write-only.'); },
    async all<T>(): Promise<SqlResult<T>> { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_READ_UNSUPPORTED', 503, 'This native statement is write-only.'); },
    async raw<T>(): Promise<T[]> { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_READ_UNSUPPORTED', 503, 'This native statement is write-only.'); },
  };
  return statement;
}

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

/** Byte-identical to the workflow command application's replay fingerprint. */
async function commandFingerprint(actor: WorkContext, operation: string, recordId: string, input: unknown) {
  return sha256(JSON.stringify({
    actor: actor.userId, assignment: actor.assignmentId, role: actor.role, authority: actor.authority,
    company: actor.companyId, branch: actor.branchId, department: actor.departmentId,
    operation, recordId, input,
  }));
}

/**
 * Native commit for the one-write Commerce setup families. The owner write and
 * the workflow receipt share one native ledger unit; every caller-unit guard
 * asserted by the retired executeCommand stays on the caller unit. No TS writer
 * and no fallback remain at the call site.
 */
export async function nativePostingCommit<Result extends Record<string, unknown>>(
  database: SqlDatabase, actor: WorkContext, key: string, operation: string,
  input: unknown, recordId: string, version: number, result: Result,
  kind: CommerceOwnerWriteKind, values: readonly unknown[], effects: SqlStatement[] = [],
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(database, actor, key, operation, recordId, input);
  if (prior) return prior;
  const prepared = await prepareOwnerCommandStatements(database, actor, key, operation, input, recordId, version, effects);
  const requestHash = await commandFingerprint(actor, operation, recordId, input);
  const envelope: CommerceReceiptEnvelope = {
    operation, recordId, requestHash, result: result as Record<string, unknown>,
    authority: {
      role: actor.role, assignmentId: actor.assignmentId, iam: actor.iam, ...actor.authority,
      companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId,
    },
  };
  try {
    const guards = [
      ...workContextGuards(database, actor, key),
      ...iamMutationGuards(database, actor, key),
      workflowAssignmentGuard(database, actor, key),
      ...prepared,
    ];
    // Resolve native assertion descriptors onto the caller's open unit, exactly
    // as the workflow command application's batch boundary does.
    await executeWithNativeEffects(database, guards, {
      now: Date.now(), db: database, companyId: actor.companyId, key,
    });
  } catch (error) { throw financialConstraintError(error) ?? error; }
  try {
    const stored = await nativeCommerceCommand(kind, values, recordId, actor.userId, key, actor.companyId, envelope);
    if (!isRecord(stored) || stored.id !== result.id || stored.status !== result.status || stored.version !== result.version)
      throw new ApiError(503, 'COMMERCE_OWNER_WRITE_RECEIPT_INVALID', 'The native Commerce receipt did not match the requested command.');
  } catch (error) {
    if (['40001', '40P01'].includes((error as { code?: unknown }).code as string)) throw error;
    try {
      if (actor.authority) {
        const active = await workflowActiveContext(database, actor);
        if (!active || active.revision !== actor.authority.revision || active.assignment_id !== actor.assignmentId || active.assignment_version !== actor.authority.assignmentVersion)
          throw new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
        if (!await workflowActiveGrant(database, actor, Date.now()))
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
