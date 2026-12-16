import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { LeaveListRow, LeaveType } from '@erpx/people-payroll-server/domain/leave-self-service';

/**
 * Native Leave summary/list transport. The Axum owner executes the Company and
 * staff scoped reads, current IAM authority and package decision on the same
 * transaction; this module carries only the selected identities and the
 * bounded list query, and has no SQL or TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; host: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
type Row = Record<string, unknown>;

const ENV = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'PEOPLE_PAYROLL_LEAVE_SUMMARY_UNAVAILABLE', 'The native Leave summary service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 400): value is string => typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value) && !/[\u0000-\u001f/?#\\]/.test(value);
const slug = (value: unknown): value is string => text(value, 128) && /^[a-z0-9_-]+$/.test(value);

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
    if (!record(item) || !text(item.origin, 512) || !identifier(item.holdingId) || !slug(item.holdingSlug)
      || !identifier(item.companyId)) return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || origin.origin !== item.origin || origin.username || origin.password) return unavailable();
    return { origin: item.origin, host: origin.host, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  return { privateBaseUrl: value.privateBaseUrl, timeoutMs: value.timeoutMs, holdings };
}

type Sender = (url: URL, init: { method: string; headers: Record<string, string> }, timeoutMs: number) => Promise<Response>;

function holdingFor(actor: WorkContext) {
  const settings = configuration();
  const holding = settings.holdings.find(item => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug);
  if (!holding) return unavailable();
  return { settings, holding };
}

function headers(actor: WorkContext, holding: Holding): Record<string, string> {
  return {
    host: holding.host,
    origin: holding.origin,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
    ...(actor.branchId ? { 'x-erpx-workspace-branch': actor.branchId } : {}),
    ...(actor.departmentId ? { 'x-erpx-workspace-department': actor.departmentId } : {}),
  };
}

async function send(actor: WorkContext, path: string, query: string, sender: Sender): Promise<Record<string, unknown>> {
  const { settings, holding } = holdingFor(actor);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}${path}${query}`, settings.privateBaseUrl);
  let response: Response;
  try {
    response = await sender(url, { method: 'GET', headers: headers(actor, holding) }, settings.timeoutMs);
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = record(payload) && record(payload.error) ? payload.error : undefined;
      throw new ApiError(response.status, text(error?.code) ? String(error.code) : 'PEOPLE_PAYROLL_LEAVE_SUMMARY_FAILED',
        text(error?.message) ? String(error.message) : 'The native Leave read was rejected.');
    }
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const body: unknown = await response.json().catch((): unknown => null);
  if (!record(body)) return unavailable();
  return body;
}

type NativeLeaveSummary = Readonly<{
  asOf: number;
  setupRequired: boolean;
  setupMessage: string | null;
  policy: { id: string; name: string; version: number; timezone: string } | null;
  balances: { type: LeaveType; available: number; reserved: number; used: number; accrued: number }[];
  upcoming: LeaveListRow[];
  pending: LeaveListRow[];
  history: LeaveListRow[];
  holidays: { holiday_date: string; name: string }[];
  purchase?: { newWork: boolean; settleExisting: boolean; history: boolean; revision: string };
}>;

export async function nativeLeaveSummary(actor: WorkContext, sender: Sender = nativeRequest): Promise<NativeLeaveSummary> {
  const body = await send(actor, '/leave/summary', '', sender);
  const data = record(body.data) ? body.data : unavailable();
  if (typeof data.asOf !== 'number' || typeof data.setupRequired !== 'boolean' || !Array.isArray(data.balances)
    || !Array.isArray(data.upcoming) || !Array.isArray(data.pending) || !Array.isArray(data.history) || !Array.isArray(data.holidays)) return unavailable();
  return data as NativeLeaveSummary;
}

type NativeLeavePage = Readonly<{
  items: LeaveListRow[];
  hasMore: boolean;
  nextCursor: string | null;
}>;

export async function nativeLeavePage(actor: WorkContext, raw: {
  filter?: string;
  limit?: number | string;
  cursor?: string;
}, sender: Sender = nativeRequest): Promise<NativeLeavePage> {
  const query = new URLSearchParams();
  if (raw.filter !== undefined) query.set('filter', String(raw.filter));
  if (raw.limit !== undefined) query.set('limit', String(raw.limit));
  if (raw.cursor !== undefined) query.set('cursor', String(raw.cursor));
  const body = await send(actor, '/leave-requests', query.size ? `?${query}` : '', sender);
  if (!Array.isArray(body.data) || typeof body.hasMore !== 'boolean') return unavailable();
  return {
    items: body.data as LeaveListRow[],
    hasMore: body.hasMore,
    nextCursor: typeof body.nextCursor === 'string' ? body.nextCursor : null,
  };
}
