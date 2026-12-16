import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { createWorkflowCommandGuards } from '@erpx/identity-access-server/public/workflow-command-authority';
import { financialConstraintError, workContextGuards } from '@erpx/workflow-server/public/command-guards';
import { replayCommand } from '@erpx/workflow-server/public/commands';

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: ReadonlyArray<Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>>;
}>;

type SupportReceipt = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: unknown;
  authority: Record<string, unknown>;
}>;

type SupportBoundary = Readonly<{
  before?: SqlStatement[];
  after?: SqlStatement[];
  observe?: (results: SqlResult[]) => void;
}>;

const RESERVED = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

/** Strict owner transport config. Missing or malformed config fails closed. */
function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_SUPPORT_COMMAND_CONFIG;
  if (!raw) throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_UNAVAILABLE', 'The native Support service is unavailable.');
  let value: unknown;
  try { value = JSON.parse(raw); } catch { throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_CONFIGURATION_INVALID', 'Support transport is misconfigured.'); }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_CONFIGURATION_INVALID', 'Support transport is misconfigured.');
  const candidate = value as Record<string, unknown>;
  let base: URL;
  try { base = new URL(String(candidate.privateBaseUrl)); } catch { throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_CONFIGURATION_INVALID', 'Support transport is misconfigured.'); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    String(candidate.privateBaseUrl) !== base.origin ||
    !Number.isInteger(candidate.timeoutMs) || Number(candidate.timeoutMs) < 250 || Number(candidate.timeoutMs) > 30_000 ||
    !Array.isArray(candidate.holdings) || candidate.holdings.length === 0
  ) throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_CONFIGURATION_INVALID', 'Support transport is misconfigured.');
  const holdings = candidate.holdings.map((item: unknown) => {
    if (!item || typeof item !== 'object' || Array.isArray(item)) throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_CONFIGURATION_INVALID', 'Support transport is misconfigured.');
    const h = item as Record<string, unknown>;
    if (typeof h.origin !== 'string' || !/^https:\/\/[^/?#@:]+$/.test(h.origin) ||
        typeof h.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(h.holdingSlug) ||
        typeof h.holdingId !== 'string' || !h.holdingId ||
        typeof h.companyId !== 'string' || !h.companyId)
      throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_CONFIGURATION_INVALID', 'Support transport is misconfigured.');
    return { origin: h.origin, holdingSlug: h.holdingSlug, holdingId: h.holdingId, companyId: h.companyId };
  });
  return { privateBaseUrl: base.origin, timeoutMs: Number(candidate.timeoutMs), holdings };
}

function selectedHolding(config: Settings, actor: WorkContext) {
  const holding = (actor.holdingId && actor.holdingSlug)
    ? config.holdings.find(h => h.holdingId === actor.holdingId && h.holdingSlug === actor.holdingSlug)
    : config.holdings.find(h => h.companyId === actor.companyId);
  if (!holding) throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_UNAVAILABLE', 'The native Support service is unavailable.');
  return holding;
}

/** POST with an explicit Host header; fetch forbids overriding Host. */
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

function validReceipt(receipt: SupportReceipt): boolean {
  return /^[A-Za-z0-9_.-]{1,180}$/.test(receipt.operation) &&
    typeof receipt.recordId === 'string' && receipt.recordId.length >= 1 && receipt.recordId.length <= 200 &&
    !/[\x00-\x1f]/.test(receipt.recordId) &&
    /^[0-9a-f]{64}$/.test(receipt.requestHash) &&
    !!receipt.authority && typeof receipt.authority === 'object' && !Array.isArray(receipt.authority) &&
    Buffer.byteLength(JSON.stringify(receipt.result), 'utf8') <= 64 * 1024 &&
    Buffer.byteLength(JSON.stringify(receipt.authority), 'utf8') <= 16 * 1024;
}

/**
 * Post the ledger-only Support command with the caller's workflow receipt.
 * The actor headers carry user/assignment into the Rust ledger; no TypeScript
 * writer exists and a missing or malformed transport fails closed.
 */
async function supportNativeCommandReceipt(
  actor: WorkContext,
  key: string,
  now: number,
  receipt: SupportReceipt,
): Promise<void> {
  const config = configuration();
  const holding = selectedHolding(config, actor);
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key) || !validReceipt(receipt))
    throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_INVALID', 'The native Support command is invalid.');
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
  };
  if (actor.branchId) headers['x-erpx-workspace-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-workspace-department'] = actor.departmentId;
  const body = JSON.stringify({
    operation: receipt.operation,
    recordId: receipt.recordId,
    requestHash: receipt.requestHash,
    result: receipt.result,
    authority: receipt.authority,
    now,
  });
  if (Buffer.byteLength(body, 'utf8') > 256 * 1024)
    throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_INVALID', 'The native Support command is too large.');
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/support/native-command`, config.privateBaseUrl),
      headers,
      body,
      config.timeoutMs,
    );
  } catch { throw new ApiError(503, 'NATIVE_SUPPORT_COMMAND_UNAVAILABLE', 'The native Support service is unavailable.'); }
  const payload = response.value as { data?: unknown; error?: { code?: string; message?: string } } | null;
  if (response.status !== 200 || !payload?.data)
    throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_SUPPORT_COMMAND_FAILED', payload?.error?.message ?? 'The native Support request failed.');
}

/** Run-only descriptor effects run in sequence in place; prepared effects
 * batch after them. The commercial boundary guard and observation objects
 * are run-only by design, so this split stays classified in the terminal
 * pin. */
async function runEffects(db: SqlDatabase, effects: readonly unknown[]): Promise<SqlResult[]> {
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
 * Native Support finalize. Replay and caller purchase/guard effects stay in
 * TypeScript; the workflow receipt/audit/outbox executes in Rust under the
 * caller Idempotency-Key. There is no TypeScript `executeCommand` fallback.
 */
export async function nativeSupportCommandCommit<Result extends Record<string, unknown>>(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: readonly SqlStatement[],
  boundary?: SupportBoundary,
  now: number = Date.now(),
): Promise<Result> {
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(db, actor, key, operation, recordId, input);
  if (prior) return prior;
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
    const results = await runEffects(db, [
      ...(boundary?.before ?? []),
      ...workContextGuards(db, actor, key),
      ...iamMutationGuards(db, actor, key),
      workflowAssignmentGuard(db, actor, key),
      ...effects,
      ...(boundary?.after ?? []),
    ]);
    boundary?.observe?.(results);
    await supportNativeCommandReceipt(actor, key, now, {
      operation,
      recordId,
      requestHash,
      result,
      authority,
    });
  } catch (error) {
    const finance = financialConstraintError(error);
    if (finance) throw finance;
    if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
  await clearWorkflowCommandAssertions(db, key).run();
  return result;
}
