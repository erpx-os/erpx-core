import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Native leave department-override transport. A department override approves
 * or rejects one pending leave step on behalf of the assigned approver; the
 * decision executes on the Rust leave backend (POST
 * .../leave-requests/{id}/approve | transition) with the current browser
 * session proof and the rendered work selection forwarded verbatim. This
 * module carries only the selected identities and the decision body, and has
 * no SQL or TypeScript fallback: any missing proof, selection or
 * configuration fails closed. Configuration shape mirrors the leave summary
 * transport (`native-leave-summary.ts`) over the shared
 * `ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG`; the summary additionally requires a
 * per-Holding `companyId`, which the decision path does not need because the
 * PDA binds the Company from its own registration and cross-checks it
 * against the forwarded selection.
 */
type Holding = Readonly<{ origin: string; host: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
export type NativeLeaveDecisionSender = (url: URL, init: { method: string; headers: Record<string, string>; body?: string }, timeoutMs: number) => Promise<Response>;
export type NativeLeaveDecisionResult = Readonly<{ id: string; state: string; version: number; cancellationState?: string }>;
export type NativeLeaveDecisionInput = Readonly<{ id: string; outcome: 'approve' | 'reject'; expectedVersion: number; reason: string }>;

const ENV = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'PEOPLE_PAYROLL_LEAVE_DECISION_UNAVAILABLE', 'The native Leave decision service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 400): value is string => typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value) && !/[\u0000-\u001f/?#\\]/.test(value);
const slug = (value: unknown): value is string => text(value, 128) && /^[a-z0-9_-]+$/.test(value);
const leaveId = (value: string): boolean => value.length >= 1 && value.length <= 180 && /^[A-Za-z0-9_.:-]+$/.test(value);

function configuration(raw = process.env[ENV]): Settings {
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || !text(value.privateBaseUrl, 512) || typeof value.timeoutMs !== 'number'
    || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000
    || !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port
    || reservedPorts.has(Number(base.port)) || (Number(base.port) >= 3200 && Number(base.port) <= 3299)
    || base.username || base.password || base.origin !== value.privateBaseUrl) return unavailable();
  const holdings = value.holdings.map((item) => {
    if (!record(item) || !text(item.origin, 512) || !identifier(item.holdingId) || !slug(item.holdingSlug)) return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || origin.origin !== item.origin || origin.username || origin.password) return unavailable();
    return { origin: item.origin, host: origin.host, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  return { privateBaseUrl: value.privateBaseUrl, timeoutMs: value.timeoutMs, holdings };
}

/**
 * One department-override leave decision on the native backend. The cookie
 * is the browser session forwarded by the authority route; the company,
 * user, assignment, revision and assignment-version headers are the rendered
 * work selection the PDA mutation guard requires complete. Approve posts
 * the retained decision body; reject posts the lifecycle body with
 * `action: 'reject'`, exactly as the retired TypeScript writers did. The
 * idempotency key is the route key, forwarded unchanged so a same-key retry
 * replays in the PDA ledger. A 4xx rejection passes through with its status
 * and code; transport and 5xx failures fail closed as unavailable.
 */
export async function nativeLeaveOverrideDecision(
  actor: WorkContext,
  cookie: string | null,
  input: NativeLeaveDecisionInput,
  key: string,
  sender: NativeLeaveDecisionSender = nativeRequest,
): Promise<NativeLeaveDecisionResult> {
  if (!leaveId(input.id)) throw new ApiError(422, 'VALIDATION_FAILED', 'Invalid leave id.');
  if (!cookie) throw new ApiError(503, 'PEOPLE_PAYROLL_LEAVE_DECISION_COOKIE_REQUIRED', 'The native Leave decision requires the current session.');
  const authority = actor.authority;
  if (!authority || !Number.isSafeInteger(authority.revision) || !Number.isSafeInteger(authority.assignmentVersion))
    throw new ApiError(503, 'PEOPLE_PAYROLL_LEAVE_DECISION_SELECTION_REQUIRED', 'The native Leave decision requires the current work selection.');
  const settings = configuration();
  const holding = settings.holdings.find(item => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug);
  if (!holding) return unavailable();
  const headers: Record<string, string> = {
    host: holding.host,
    origin: holding.origin,
    accept: 'application/json',
    'content-type': 'application/json',
    'idempotency-key': key,
    cookie,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(authority.revision),
    'x-erpx-context-assignment-version': String(authority.assignmentVersion),
  };
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  const path = input.outcome === 'approve' ? 'approve' : 'transition';
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/leave-requests/${encodeURIComponent(input.id)}/${path}`, settings.privateBaseUrl);
  const body = JSON.stringify(input.outcome === 'approve'
    ? { expectedVersion: input.expectedVersion, note: input.reason, override: true }
    : { action: 'reject', expectedVersion: input.expectedVersion, note: input.reason, override: true });
  let response: Response;
  try {
    response = await sender(url, { method: 'POST', headers, body }, settings.timeoutMs);
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = record(payload) && record(payload.error) ? payload.error : undefined;
      throw new ApiError(response.status, text(error?.code) ? String(error.code) : 'PEOPLE_PAYROLL_LEAVE_DECISION_FAILED',
        text(error?.message) ? String(error.message) : 'The native Leave decision was rejected.');
    }
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!record(payload) || !record(payload.data)) return unavailable();
  const data = payload.data;
  if (typeof data.id !== 'string' || typeof data.state !== 'string' || typeof data.version !== 'number') return unavailable();
  return typeof data.cancellationState === 'string'
    ? { id: data.id, state: data.state, version: data.version, cancellationState: data.cancellationState }
    : { id: data.id, state: data.state, version: data.version };
}
