import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeConfiguration, type NativeHolding, type NativeSettings } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict server-side client for the native crm axum command route. This is
 * the only write transport for the migrated statement kinds: it carries no SQL
 * and offers no TypeScript fallback. The route executes the owner Postgres
 * statement inside the caller's unit with the receipt/audit/outbox ledger. A
 * missing transport or invalid reply fails closed.
 */
type Reply = Readonly<{ data?: { kind?: unknown; rows?: unknown }; error?: { code?: string; message?: string } }>;
type NativeCrmResult = Readonly<{ rows: Record<string, unknown>[]; rowCount: number; kind: string }>;

const unavailable = (): never => { throw new ApiError(503, 'CRM_NATIVE_COMMAND_UNAVAILABLE', 'The native crm service is unavailable.'); };
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;

function reply(value: unknown): NativeCrmResult {
  if (!record(value)) return unavailable();
  const body = value as Reply;
  if (!record(body.data) || typeof body.data.kind !== 'string' || !Number.isSafeInteger(body.data.rows) || Number(body.data.rows) < 0) return unavailable();
  return { rows: [], rowCount: Number(body.data.rows), kind: body.data.kind };
}

function keyFor(kind: string, values: readonly unknown[]): string {
  return 'CRM_NATIVE:native:' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex');
}

function target(config: NativeSettings, holding: NativeHolding, companyId: string): Record<string, string> {
  return {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'content-type': 'application/json',
    accept: 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': '',
    'x-erpx-context-company': companyId,
    'x-erpx-context-holding': holding.holdingId,
  };
}

async function post(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<NativeCrmResult> {
  if (new TextEncoder().encode(body).length > 256 * 1024) return unavailable();
  let response: Response;
  try { response = await fetch(url, { method: 'POST', headers, body, cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(timeoutMs) }); }
  catch { return unavailable(); }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const err = record(payload) ? (payload as Reply).error : undefined;
      throw new ApiError(response.status, err?.code ?? 'CRM_NATIVE_COMMAND_FAILED', err?.message ?? 'The native crm command was rejected.');
    }
    return unavailable();
  }
  return reply(await response.json().catch((): unknown => null));
}

/** Execute one command through the private axum route in a browser WorkContext. */
async function CRM_NATIVECommand(
  actor: WorkContext, kind: string, values: unknown[], key = keyFor(kind, values), now = Date.now(),
): Promise<NativeCrmResult> {
  const config = nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG, unavailable);
  const holding = config.holdings.find(h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId);
  if (!holding || !identifier(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key)) return unavailable();
  const headers = target(config, holding, actor.companyId);
  headers['idempotency-key'] = key;
  headers['x-erpx-context-assignment'] = actor.assignmentId;
  if (actor.authority) {
    headers['x-erpx-context-user'] = actor.userId;
    headers['x-erpx-context-revision'] = String(actor.authority.revision);
    headers['x-erpx-context-assignment-version'] = String(actor.authority.assignmentVersion);
  }
  if (actor.branchId) headers['x-erpx-workspace-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-workspace-department'] = actor.departmentId;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/crm/native-command`, config.privateBaseUrl);
  return post(url, headers, JSON.stringify({ kind, values, now }), config.timeoutMs);
}

/** Eager variant for write statements that were previously batched by the
 * workflow command layer. It executes immediately through the axum route with
 * the receipt/audit/outbox ledger in the caller unit. */
export async function nativeCrmExecute(
  actor: WorkContext, kind: string, values: unknown[], key: string, now = Date.now(),
): Promise<number> {
  const result = await CRM_NATIVECommand(actor, kind, values, key, now);
  return result.rowCount;
}
