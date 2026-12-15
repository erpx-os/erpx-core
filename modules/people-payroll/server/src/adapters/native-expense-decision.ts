import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Native expense department-override decision transport. Mirrors
 * `nativeLeaveOverrideDecision`: the decision executes on the Rust
 * expenses backend (`POST .../expenses/{id}/approve | reject`) with the
 * current browser session proof and the rendered work selection
 * forwarded verbatim; no SQL or TypeScript fallback. The body is the
 * retained decision shape `{expectedVersion, reason, override: true}`
 * (`ExpenseDecisionInput::parse`, `domain/expense.rs:258-264`); the
 * idempotency key is the route key, forwarded unchanged so a same-key
 * retry replays in the PDA ledger.
 */
export type NativeExpenseDecisionSender = (url: URL, init: { method: string; headers: Record<string, string>; body?: string }, timeoutMs: number) => Promise<Response>;
export type NativeExpenseDecisionResult = Readonly<{ id: string; status: string; stage?: string; version: number }>;
export type NativeExpenseDecisionInput = Readonly<{ id: string; outcome: 'approve' | 'reject'; expectedVersion: number; reason: string }>;
type Holding = Readonly<{ origin: string; host: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const ENV = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'PEOPLE_PAYROLL_EXPENSE_DECISION_UNAVAILABLE', 'The native Expense decision service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 400): value is string => typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value) && !/[\u0000-\u001f/?#\\]/.test(value);
const slug = (value: unknown): value is string => text(value, 128) && /^[a-z0-9_-]+$/.test(value);
const expenseId = (value: string): boolean => value.length >= 1 && value.length <= 180 && /^[A-Za-z0-9_.:-]+$/.test(value);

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

export async function nativeExpenseOverrideDecision(
  actor: WorkContext,
  cookie: string | null,
  input: NativeExpenseDecisionInput,
  key: string,
  sender: NativeExpenseDecisionSender = nativeRequest,
): Promise<NativeExpenseDecisionResult> {
  if (!expenseId(input.id)) throw new ApiError(422, 'VALIDATION_FAILED', 'Invalid expense id.');
  if (!cookie) throw new ApiError(503, 'PEOPLE_PAYROLL_EXPENSE_DECISION_COOKIE_REQUIRED', 'The native Expense decision requires the current session.');
  const authority = actor.authority;
  if (!authority || !Number.isSafeInteger(authority.revision) || !Number.isSafeInteger(authority.assignmentVersion))
    throw new ApiError(503, 'PEOPLE_PAYROLL_EXPENSE_DECISION_SELECTION_REQUIRED', 'The native Expense decision requires the current work selection.');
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
  if (actor.branchId) headers['x-erpx-context-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-context-department'] = actor.departmentId;
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/expenses/${encodeURIComponent(input.id)}/${input.outcome}`, settings.privateBaseUrl);
  const body = JSON.stringify({ expectedVersion: input.expectedVersion, reason: input.reason, override: true });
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
      throw new ApiError(response.status, text(error?.code) ? String(error.code) : 'PEOPLE_PAYROLL_EXPENSE_DECISION_FAILED',
        text(error?.message) ? String(error.message) : 'The native Expense decision was rejected.');
    }
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!record(payload) || !record(payload.data)) return unavailable();
  const data = payload.data;
  if (typeof data.id !== 'string' || typeof data.status !== 'string' || typeof data.version !== 'number') return unavailable();
  return typeof data.stage === 'string'
    ? { id: data.id, status: data.status, stage: data.stage, version: data.version }
    : { id: data.id, status: data.status, version: data.version };
}
