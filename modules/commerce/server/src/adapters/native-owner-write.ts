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

type Holding = Readonly<{
  host: string;
  holdingSlug: string;
  origin: string;
  holdingId?: string;
  companyId?: string;
}>;
type NativeConfig = Readonly<{
  base: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;
type HoldingSelection = Readonly<{
  holdingId?: string;
  holdingSlug?: string;
  companyId?: string;
}>;
export class NativeCommerceOwnerWriteError extends Error {
  readonly code: string; readonly status: number;
  constructor(code: string, status: number, message: string) { super(message); this.name = 'NativeCommerceOwnerWriteError'; this.code = code; this.status = status; }
}
const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
function invalidConfig(): never {
  throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_CONFIG_INVALID', 503, 'The native Commerce transport is misconfigured.');
}
function holding(value: unknown): Holding {
  if (!isRecord(value)) invalidConfig();
  const entry = value as Record<string, unknown>;
  let origin: URL;
  try { origin = new URL(String(entry.origin)); } catch { return invalidConfig(); }
  if (origin.protocol !== 'https:' ||
      typeof entry.host !== 'string' || entry.host !== origin.host ||
      typeof entry.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(entry.holdingSlug) ||
      (entry.holdingId !== undefined && (typeof entry.holdingId !== 'string' || !entry.holdingId || entry.holdingId.length > 200)) ||
      (entry.companyId !== undefined && (typeof entry.companyId !== 'string' || !entry.companyId || entry.companyId.length > 200)))
    invalidConfig();
  return {
    host: entry.host as string,
    holdingSlug: entry.holdingSlug as string,
    origin: origin.origin,
    ...(typeof entry.holdingId === 'string' ? { holdingId: entry.holdingId } : {}),
    ...(typeof entry.companyId === 'string' ? { companyId: entry.companyId } : {}),
  };
}
function config(): NativeConfig {
  const raw = process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  if (raw === undefined) throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_UNAVAILABLE', 503, 'The native Commerce service is not configured.');
  let value: { privateBaseUrl?: unknown; host?: unknown; holdingSlug?: unknown; origin?: unknown; timeoutMs?: unknown; holdings?: unknown };
  try { value = JSON.parse(raw) as typeof value; } catch { throw new NativeCommerceOwnerWriteError('COMMERCE_OWNER_WRITE_CONFIG_INVALID', 503, 'The native Commerce transport is misconfigured.'); }
  let base: URL;
  try { base = new URL(String(value.privateBaseUrl)); }
  catch { return invalidConfig(); }
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) ||
      !Number.isInteger(value.timeoutMs) || (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30000)
    invalidConfig();
  let holdings: Holding[];
  if (Array.isArray(value.holdings)) {
    if (value.holdings.length < 1 || value.holdings.length > 64) invalidConfig();
    holdings = (value.holdings as unknown[]).map(holding);
  } else {
    holdings = [holding(value)];
  }
  const targets = new Set<string>();
  const identities = new Set<string>();
  for (const entry of holdings) {
    const key = JSON.stringify([entry.host, entry.holdingSlug, entry.companyId ?? '']);
    if (targets.has(key)) invalidConfig();
    targets.add(key);
    if (entry.holdingId !== undefined) {
      const identity = JSON.stringify([entry.holdingId, entry.holdingSlug, entry.companyId ?? '']);
      if (identities.has(identity)) invalidConfig();
      identities.add(identity);
    }
  }
  return { base: base.origin, timeoutMs: value.timeoutMs as number, holdings };
}
function target(cfg: NativeConfig, selection: HoldingSelection): Holding {
  const matches = cfg.holdings.filter(entry =>
    (selection.holdingId === undefined || entry.holdingId === undefined || entry.holdingId === selection.holdingId) &&
    (selection.holdingSlug === undefined || entry.holdingSlug === selection.holdingSlug) &&
    (selection.companyId === undefined || entry.companyId === undefined || entry.companyId === selection.companyId),
  );
  if (matches.length === 1) return matches[0]!;
  if (matches.length === 0 && cfg.holdings.length === 1 && cfg.holdings[0]!.holdingId === undefined && cfg.holdings[0]!.companyId === undefined)
    return cfg.holdings[0]!;
  throw new NativeCommerceOwnerWriteError('WORK_CONTEXT_CHANGED', 409, 'The selected Holding is unavailable.');
}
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
  body: string, actorId: string, idempotencyKey: string, receipt: boolean, selection: HoldingSelection = {}, companyId?: string,
): Promise<{ id: string; kind: string } | Record<string, unknown>> {
  const cfg = config();
  const selected = target(cfg, selection);
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(selected.holdingSlug)}/commerce/owner-write`, cfg.base),
      {
        host: selected.host, origin: selected.origin, accept: 'application/json', 'content-type': 'application/json',
        'idempotency-key': idempotencyKey, 'x-erpx-context-user': actorId,
        ...(companyId !== undefined ? { 'x-erpx-context-company': companyId } : {}),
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
  actorId: string, idempotencyKey: string, companyId?: string, holding?: HoldingSelection,
): Promise<{ id: string; kind: string }> {
  const body = JSON.stringify({ kind, values, recordId, companyId: companyId ?? recordId });
  return (await ownerWrite(body, actorId, idempotencyKey, false, { ...holding, companyId: holding?.companyId ?? companyId }, companyId ?? recordId)) as { id: string; kind: string };
}

/** Ledger-preserving variant: one owner write carries the workflow receipt.
 * No TypeScript receipt writer or fallback remains at the call site. */
export async function nativeCommerceCommand(
  kind: CommerceOwnerWriteKind, values: readonly unknown[], recordId: string,
  actorId: string, idempotencyKey: string, companyId: string,
  receipt: CommerceReceiptEnvelope, holding?: HoldingSelection,
): Promise<Record<string, unknown>> {
  const body = JSON.stringify({
    kind, values, recordId, companyId, ...envelope(receipt),
  });
  return (await ownerWrite(body, actorId, idempotencyKey, true, { ...holding, companyId: holding?.companyId ?? companyId }, companyId)) as Record<string, unknown>;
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
  holding?: HoldingSelection,
): SqlStatement {
  const statement: SqlStatement = {
    bind() { return statement; },
    async run<T>(): Promise<SqlResult<T>> {
      await nativeCommerceOwnerWrite(kind, values, recordId, actorId, idempotencyKey, companyId, holding);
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
    const stored = await nativeCommerceCommand(kind, values, recordId, actor.userId, key, actor.companyId, envelope, { holdingId: actor.holdingId, holdingSlug: actor.holdingSlug });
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
