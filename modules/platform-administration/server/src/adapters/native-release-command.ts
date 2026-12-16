import 'server-only';
import { createHash } from 'node:crypto';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { createWorkflowCommandGuards } from '@erpx/identity-access-server/public/workflow-command-authority';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';

/**
 * Strict server-side transport and executor for the native Platform
 * Administration release command route. It carries no SQL and has no
 * TypeScript fallback: the owner axum route executes the admitted statement
 * family and the workflow-compatible receipt/audit/outbox ledger in one
 * serializable unit. Replay and guards stay in TypeScript; only the business
 * write and its ledger cross the wire.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

type ReleaseWrite = Readonly<{ kind: string; values: readonly unknown[] }>;
type ReleaseReceipt = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: unknown;
  authority: Record<string, unknown>;
}>;

type Reply = Readonly<{
  data?: { kind?: unknown };
  error?: { code?: string; message?: string };
}>;

const { workflowWorkContextGuards, workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: string): boolean => /^[A-Za-z0-9_.-]{1,120}$/.test(value);

function unavailable(): never {
  throw new ApiError(503, 'PLATFORM_RELEASE_COMMAND_UNAVAILABLE', 'The native Platform Administration service is unavailable.');
}

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PLATFORM_RELEASE_COMMAND_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return unavailable();
  const timeoutMs = value.timeoutMs;
  if (typeof timeoutMs !== 'number' || !Number.isSafeInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30000) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(Number(base.port)) ||
    (Number(base.port) >= 3200 && Number(base.port) <= 3299) ||
    base.username || base.password || value.privateBaseUrl !== base.origin
  ) return unavailable();
  const holdings = value.holdings.map((item: unknown): Holding => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' || typeof item.holdingId !== 'string' || typeof item.companyId !== 'string') return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (
      origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
      !/^[a-z0-9_-]+$/.test(item.holdingSlug) || !item.holdingId || !item.companyId
    ) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: value.privateBaseUrl, holdings, timeoutMs };
}

/** Same fingerprint the workflow replay verifier computes. */
function releaseCommandFingerprint(
  actor: WorkContext,
  operation: string,
  recordId: string,
  input: unknown,
): string {
  const value = {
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
  };
  return createHash('sha256').update(JSON.stringify(value)).digest('hex');
}

function authorityOf(actor: WorkContext): Record<string, unknown> {
  return {
    role: actor.role,
    assignmentId: actor.assignmentId,
    iam: actor.iam,
    ...actor.authority,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
  };
}

function fields(receipt: ReleaseReceipt): Record<string, unknown> {
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(receipt.operation) ||
    typeof receipt.recordId !== 'string' || receipt.recordId.length < 1 || receipt.recordId.length > 200 ||
    receipt.recordId.includes('\0') ||
    !/^[0-9a-f]{64}$/.test(receipt.requestHash) ||
    !receipt.authority || Array.isArray(receipt.authority) ||
    new TextEncoder().encode(JSON.stringify(receipt.result)).length > 64 * 1024 ||
    new TextEncoder().encode(JSON.stringify(receipt.authority)).length > 16 * 1024
  ) return unavailable();
  return {
    operation: receipt.operation,
    recordId: receipt.recordId,
    requestHash: receipt.requestHash,
    result: receipt.result,
    authority: receipt.authority,
  };
}

/** Execute one native release command family in Rust on one serializable unit. */
async function nativeReleaseCommand(
  actor: WorkContext,
  writes: readonly ReleaseWrite[],
  key: string,
  now: number,
  receipt: ReleaseReceipt,
): Promise<void> {
  const config = configuration();
  const holding = config.holdings.find(
    item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
  );
  if (
    !holding || writes.length < 1 || writes.length > 64 ||
    !/^[A-Za-z0-9:_.-]{8,180}$/.test(key)
  ) return unavailable();
  const primary = writes[0]!;
  if (!identifier(primary.kind) || primary.values.length < 1 || primary.values.length > 64) return unavailable();
  const followups = writes.slice(1);
  for (const item of followups) {
    if (!identifier(item.kind) || item.values.length < 1 || item.values.length > 64) return unavailable();
  }
  const headers = new Headers({
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'content-type': 'application/json',
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-revision': String(actor.authority?.revision ?? 0),
    'x-erpx-context-assignment-version': String(actor.authority?.assignmentVersion ?? 0),
  });
  if (actor.branchId) headers.set('x-erpx-workspace-branch', actor.branchId);
  if (actor.departmentId) headers.set('x-erpx-workspace-department', actor.departmentId);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/platform/native-command`,
    config.privateBaseUrl,
  );
  const body = JSON.stringify({
    kind: primary.kind,
    values: primary.values,
    now,
    ...fields(receipt),
    ...(followups.length
      ? { statements: followups.map(item => ({ kind: item.kind, values: item.values })) }
      : {}),
  });
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers,
      body,
      cache: 'no-store',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = record(payload) ? (payload as Reply).error : undefined;
      throw new ApiError(response.status, error?.code ?? 'PLATFORM_RELEASE_COMMAND_FAILED', error?.message ?? 'The native release command was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null) as Reply | null;
  if (!payload?.data || typeof payload.data.kind !== 'string') return unavailable();
}

/** Execute guard statements on the caller's unit with native context bound. */
async function runGuards(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  effects: readonly SqlStatement[],
  now: number,
): Promise<void> {
  const context = { db, companyId: actor.companyId, key, now };
  for (const effect of effects) {
    const shim = effect as SqlStatement & { withContext?: (value: typeof context) => SqlStatement };
    await (typeof shim.withContext === 'function' ? shim.withContext(context) : effect).run();
  }
}

type ReleaseCommandOptions = Readonly<{
  guards: readonly SqlStatement[];
  writes: readonly ReleaseWrite[];
  events?: readonly SqlStatement[];
  now?: number;
}>;

/**
 * Purpose-built replacement for `executeCommand` at the four release sites.
 * Replay and every guard remain in TypeScript; the business write and its
 * receipt/audit/outbox ledger execute in Rust on the owner unit.
 */
export async function executeReleaseCommand(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  operation: string,
  recordId: string,
  input: unknown,
  result: unknown,
  options: ReleaseCommandOptions,
): Promise<unknown> {
  const now = options.now ?? Date.now();
  const requestHash = releaseCommandFingerprint(actor, operation, recordId, input);
  const guards: SqlStatement[] = [
    ...workflowWorkContextGuards(db, actor, key),
    ...iamMutationGuards(db, actor, key),
    workflowAssignmentGuard(db, actor, key),
    ...options.guards,
  ];
  await runGuards(db, actor, key, guards, now);
  await nativeReleaseCommand(actor, options.writes, key, now, {
    operation,
    recordId,
    requestHash,
    result,
    authority: authorityOf(actor),
  });
  const events = options.events ?? [];
  const clear = await nativeClearCommandAssertions(db, actor.companyId, key);
  await runGuards(db, actor, key, [...events, clear], now);
  return result;
}

