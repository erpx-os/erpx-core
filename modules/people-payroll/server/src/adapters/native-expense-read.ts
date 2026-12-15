import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { canManagePeople } from '@erpx/people-payroll-server/public/people-directory';
import type { ExpenseRow } from '@erpx/people-payroll-server/adapters/expense-read';

/**
 * Native expense options/detail reads (`native_r3_expenses` router:
 * `GET /expenses` root options, `GET /expenses/{id}` detail bundle —
 * the same nine-key bundle `createExpenseDetail` projected). The Axum
 * owner executes the scoped reads and purchase presentation on one
 * transaction; this module carries only the selected identities, and
 * has no SQL or TypeScript fallback. Mirrors the Leave summary
 * transport over the shared `ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG`.
 */
type Holding = Readonly<{ origin: string; host: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
export type NativeExpenseOptions = Readonly<{ people: ExpenseRow[]; accounts: ExpenseRow[]; periods: ExpenseRow[]; payees: ExpenseRow[]; selfUserId: string; companyId: string; assignmentId: string }>;
export type NativeExpenseDetail = Readonly<{ expense: ExpenseRow; attachments: ExpenseRow[]; history: ExpenseRow[]; payments: ExpenseRow[]; decisions: ExpenseRow[]; paymentDrafts: ExpenseRow[]; paymentAttachments: ExpenseRow[]; approval: Record<string, unknown>; permittedActions: string[] }>;
type Sender = (url: URL, init: { method: string; headers: Record<string, string> }, timeoutMs: number) => Promise<Response>;

const ENV = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'PEOPLE_PAYROLL_EXPENSE_READ_UNAVAILABLE', 'The native Expense read service is unavailable.');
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

function headers(actor: WorkContext, holding: Holding): Record<string, string> {
  return {
    host: holding.host,
    origin: holding.origin,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
    ...(actor.branchId ? { 'x-erpx-context-branch': actor.branchId } : {}),
    ...(actor.departmentId ? { 'x-erpx-context-department': actor.departmentId } : {}),
    ...(canManagePeople(actor) ? { 'x-erpx-context-people-manager': '1' } : {}),
  };
}

async function send(actor: WorkContext, path: string, sender: Sender): Promise<Record<string, unknown>> {
  const settings = configuration();
  const holding = settings.holdings.find(item => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug);
  if (!holding) return unavailable();
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}${path}`, settings.privateBaseUrl);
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
      throw new ApiError(response.status, text(error?.code) ? String(error.code) : 'PEOPLE_PAYROLL_EXPENSE_READ_FAILED',
        text(error?.message) ? String(error.message) : 'The native Expense read was rejected.');
    }
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const body: unknown = await response.json().catch((): unknown => null);
  if (!record(body) || !record(body.data)) return unavailable();
  return body.data;
}

/** Native `{people, accounts, periods, payees, selfUserId, companyId, assignmentId}` root options. */
export async function nativeExpenseOptions(actor: WorkContext, sender: Sender = nativeRequest): Promise<NativeExpenseOptions> {
  const data = await send(actor, '/expenses', sender);
  const options = record(data.options) ? data.options : unavailable();
  if (!Array.isArray(options.people) || !Array.isArray(options.accounts) || !Array.isArray(options.periods) || !Array.isArray(options.payees)
    || typeof options.selfUserId !== 'string' || typeof options.companyId !== 'string' || typeof options.assignmentId !== 'string') return unavailable();
  return options as NativeExpenseOptions;
}

/** Native nine-key detail bundle for one visible expense. */
export async function nativeExpenseDetail(actor: WorkContext, id: string, sender: Sender = nativeRequest): Promise<NativeExpenseDetail> {
  if (!expenseId(id)) throw new ApiError(422, 'VALIDATION_FAILED', 'Invalid expense id.');
  const data = await send(actor, `/expenses/${encodeURIComponent(id)}`, sender);
  if (!record(data.expense) || !record(data.approval) || !Array.isArray(data.permittedActions)
    || !data.permittedActions.every(action => typeof action === 'string')
    || !Array.isArray(data.attachments) || !Array.isArray(data.history) || !Array.isArray(data.payments)
    || !Array.isArray(data.decisions) || !Array.isArray(data.paymentDrafts) || !Array.isArray(data.paymentAttachments)) return unavailable();
  return data as NativeExpenseDetail;
}
