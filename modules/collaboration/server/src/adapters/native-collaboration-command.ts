import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { executeNativePlan } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: ReadonlyArray<Readonly<{ origin: string; holdingSlug: string; holdingId: string }>>;
}>;

/** Workflow-compatible receipt envelope carried by one native command. */
type NativeCollaborationReceipt = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: unknown;
  authority: Record<string, unknown>;
}>;

export type NativeCollaborationFollowup = Readonly<{
  kind: string;
  values: readonly unknown[];
  /** Typed table selector forwarded verbatim (room/team/social_draft). */
  target?: string;
}>;

type Reply = Readonly<{
  data?: unknown;
  context?: { companyId?: string; kind?: string };
  error?: { code?: string; message?: string };
}>;

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const identifier = (value: string): boolean => /^[a-z0-9_]{3,90}$/.test(value);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  if (!raw) throw unavailable();
  try {
    return JSON.parse(raw) as Settings;
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_CONFIGURATION_INVALID', 'Collaboration transport is misconfigured.');
  }
}

function unavailable(): ApiError {
  return new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
}

function fields(receipt: NativeCollaborationReceipt): Record<string, unknown> {
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(receipt.operation) ||
    typeof receipt.recordId !== 'string' || receipt.recordId.length < 1 || receipt.recordId.length > 200 ||
    /\x00|[\x00-\x1f]/.test(receipt.recordId) ||
    !/^[0-9a-f]{64}$/.test(receipt.requestHash) ||
    !receipt.authority || Array.isArray(receipt.authority) ||
    new TextEncoder().encode(JSON.stringify(receipt.result)).length > 64 * 1024 ||
    new TextEncoder().encode(JSON.stringify(receipt.authority)).length > 16 * 1024
  )
    throw unavailable();
  return {
    operation: receipt.operation,
    recordId: receipt.recordId,
    requestHash: receipt.requestHash,
    result: receipt.result,
    authority: receipt.authority,
  };
}

/** Execute one fixed Collaboration command family in Rust on one serializable
 * unit. The kind selects owner SQL; no SQL text or TS fallback crosses the wire. */
export async function nativeCollaborationCommand(
  actor: WorkContext,
  kind: string,
  values: readonly unknown[],
  key: string,
  now = Date.now(),
  receipt?: NativeCollaborationReceipt,
  followups: readonly NativeCollaborationFollowup[] = [],
  /**
   * Caller transaction. When present (with a receipt), the admitted
   * family + ledger are planned by Rust and executed here on the
   * caller's unit — the Rust-owned transaction would deadlock against
   * the caller's share locks taken by enforced purchase/guard steps.
   */
  database?: SqlDatabase,
  /** Typed table selector for target-clause main kinds (room/team/social_draft). */
  target?: string,
): Promise<Reply['data']> {
  const config = configuration();
  const holding = config.holdings.find(
    item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
  );
  if (
    !holding ||
    !identifier(kind) ||
    values.length < 1 || values.length > 64 ||
    !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) ||
    followups.length > 64
  )
    throw unavailable();
  for (const item of followups) {
    if (!identifier(item.kind) || item.values.length < 1 || item.values.length > 64) throw unavailable();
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
  const base = new URL(config.privateBaseUrl);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(Number(base.port)) ||
    config.privateBaseUrl !== base.origin
  )
    throw unavailable();
  const planned = Boolean(database && receipt);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/collaboration/native-command${planned ? '-plan' : ''}`,
    config.privateBaseUrl,
  );
  const body = JSON.stringify({
    kind,
    values,
    now,
    ...(target ? { target } : {}),
    ...(receipt ? fields(receipt) : {}),
    ...(followups.length ? { statements: followups.map(item => ({ kind: item.kind, values: item.values, ...(item.target ? { target: item.target } : {}) })) } : {}),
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
  } catch {
    throw unavailable();
  }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = payload && typeof payload === 'object' ? (payload as Reply).error : undefined;
      throw new ApiError(response.status, error?.code ?? 'NATIVE_COLLABORATION_FAILED', error?.message ?? 'The native Collaboration command was rejected.');
    }
    throw unavailable();
  }
  const payload = await response.json().catch((): unknown => null) as Reply | null;
  if (!payload?.data || typeof payload.data !== 'object') throw new ApiError(503, 'NATIVE_COLLABORATION_RESPONSE_INVALID', 'The native Collaboration acknowledgement was invalid.');
  if (planned) {
    const data = payload.data as { statements?: unknown; receiptIndex?: unknown; result?: unknown };
    const statements = Array.isArray(data.statements) ? data.statements : null;
    const receiptIndex = typeof data.receiptIndex === 'number' ? data.receiptIndex : -1;
    if (!statements || receiptIndex < 0 || receiptIndex >= statements.length || !('result' in data))
      throw new ApiError(503, 'NATIVE_COLLABORATION_RESPONSE_INVALID', 'The native Collaboration acknowledgement was invalid.');
    const admitted = statements.map(statement => {
      const item = statement as { sql?: unknown; values?: unknown };
      return typeof item?.sql === 'string' && Array.isArray(item.values)
        ? { sql: item.sql, values: item.values } : null;
    });
    if (admitted.some(item => item === null))
      throw new ApiError(503, 'NATIVE_COLLABORATION_RESPONSE_INVALID', 'The native Collaboration acknowledgement was invalid.');
    const results = await executeNativePlan(database as SqlDatabase, admitted as Readonly<{ sql: string; values: readonly unknown[] }>[] );
    const stored = (results[receiptIndex]?.results?.[0] as { request_hash?: unknown } | undefined)?.request_hash;
    if (stored !== receipt?.requestHash)
      throw new ApiError(409, 'IDEMPOTENCY_CONFLICT', 'This command key belongs to a different request.');
    return data.result;
  }
  return payload.data;
}

