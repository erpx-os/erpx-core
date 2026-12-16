import 'server-only';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeConfiguration, nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the native CRM calendar lead-facts GET route.
 *
 * The axum owner at GET
 * /api/v1/holdings/{slug}/crm/calendar-lead-facts executes the exact
 * retired calendar statements (base, purchase-scoped or purchase-denied
 * by tier) and returns the exact retired rows in the `{data, context}`
 * envelope. This bridge carries no SQL, accepts no SQL from a caller and
 * never falls back to the retired TypeScript read: missing or invalid
 * configuration, an unregistered Holding or a malformed reply fails
 * closed with 503. Mirrors the sibling attachment-policy client
 * (`native-crm-attachment-policy.ts`).
 */
type CrmCalendarLeadFacts = Readonly<{
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  scopeIds: string;
  from: string;
  to: string;
  mode: 'mine' | 'team';
  userId: string;
  personId: string | null;
  search: string;
  limit: number;
}>;
type CrmCalendarLeadFactsRow = Readonly<{
  id: string;
  title: string;
  due_date: string;
  status: string;
  version: number;
  branch_id: string;
  department_id: string | null;
  owner_name: string | null;
}>;

const unavailable = (): never => {
  throw new ApiError(503, 'CRM_NATIVE_CALENDAR_LEAD_FACTS_UNAVAILABLE', 'The native CRM calendar lead-facts service is unavailable.');
};
const invalid = (): never => {
  throw new ApiError(422, 'CRM_CALENDAR_LEAD_FACTS_REQUEST_INVALID', 'Use one bounded CRM calendar lead-facts read.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const byteLength = (v: string): number => new TextEncoder().encode(v).length;
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && byteLength(v) <= 200;
const optionalIdentifier = (v: unknown): v is string | null => v === null || identifier(v);
const controlFree = (v: string): boolean => !/[\u0000-\u001f\u007f]/.test(v);
const text = (v: unknown, max: number): v is string => typeof v === 'string' && byteLength(v) <= max && controlFree(v);
const scopesValue = (v: unknown): v is string => {
  if (typeof v !== 'string' || v.length === 0 || byteLength(v) > 2048 || !controlFree(v)) return false;
  let parsed: unknown;
  try { parsed = JSON.parse(v); } catch { return false; }
  return Array.isArray(parsed) && parsed.length <= 1024 &&
    parsed.every(item => identifier(item) && controlFree(item));
};
const limitValue = (v: unknown): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0 && v <= 1_000_000;

async function read(actor: WorkContext, path: string, params: Readonly<Record<string, string>>): Promise<unknown> {
  const config = nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG, unavailable);
  const holding = config.holdings.find(h =>
    h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId && h.companyId === actor.companyId);
  if (!holding) return unavailable();
  const cookie = (await headers()).get('cookie');
  if (!cookie) throw new ApiError(401, 'UNAUTHENTICATED', 'Sign in to read the CRM calendar lead facts.');
  const context: Record<string, string> = {
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-holding': actor.holdingId,
  };
  if (actor.authority) {
    context['x-erpx-context-assignment'] = actor.assignmentId;
    context['x-erpx-context-revision'] = String(actor.authority.revision);
    context['x-erpx-context-assignment-version'] = String(actor.authority.assignmentVersion);
  }
  if (actor.scope.kind !== 'holding' && actor.scope.branchSlug)
    context['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department')
    context['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}${path}`, config.privateBaseUrl);
  for (const [name, value] of Object.entries(params)) url.searchParams.set(name, value);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        cookie,
        accept: 'application/json',
        'cache-control': 'no-cache',
        ...context,
      },
    }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status >= 400 && response.status < 500) {
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    throw new ApiError(response.status, err?.code ?? 'CRM_NATIVE_CALENDAR_LEAD_FACTS_FAILED', err?.message ?? 'The native CRM calendar lead-facts read was rejected.');
  }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!record(payload) || !record(payload.context) || !('data' in payload)) return unavailable();
  return payload.data;
}

function validFacts(actor: WorkContext, companyId: unknown): boolean {
  return identifier(companyId) && controlFree(companyId) && companyId === actor.companyId;
}

function validRow(value: unknown): value is CrmCalendarLeadFactsRow {
  return record(value) && identifier(value.id) && controlFree(value.id) &&
    text(value.title, 2000) &&
    identifier(value.due_date) && controlFree(value.due_date) &&
    identifier(value.status) && controlFree(value.status) &&
    typeof value.version === 'number' && Number.isSafeInteger(value.version) && value.version >= 0 &&
    identifier(value.branch_id) && controlFree(value.branch_id) &&
    (value.department_id === null || (identifier(value.department_id) && controlFree(value.department_id))) &&
    (value.owner_name === null || text(value.owner_name, 2000));
}

/** Read the CRM calendar lead rows from the native owner GET. */
export async function nativeCrmCalendarLeadFacts(
  actor: WorkContext,
  facts: CrmCalendarLeadFacts,
): Promise<CrmCalendarLeadFactsRow[]> {
  if (!record(facts) || !validFacts(actor, facts.companyId) ||
      !optionalIdentifier(facts.branchId) || (facts.branchId !== null && !controlFree(facts.branchId)) ||
      !optionalIdentifier(facts.departmentId) || (facts.departmentId !== null && !controlFree(facts.departmentId)) ||
      !scopesValue(facts.scopeIds) ||
      !identifier(facts.from) || !controlFree(facts.from) ||
      !identifier(facts.to) || !controlFree(facts.to) ||
      (facts.mode !== 'mine' && facts.mode !== 'team') ||
      !identifier(facts.userId) || !controlFree(facts.userId) ||
      !optionalIdentifier(facts.personId) || (facts.personId !== null && !controlFree(facts.personId)) ||
      !text(facts.search, 2000) ||
      !limitValue(facts.limit)) {
    return invalid();
  }
  const params: Record<string, string> = {
    company: facts.companyId,
    scopes: facts.scopeIds,
    from: facts.from,
    to: facts.to,
    mode: facts.mode,
    user: facts.userId,
    search: facts.search,
    limit: String(facts.limit),
  };
  if (facts.branchId !== null) params.branch = facts.branchId;
  if (facts.departmentId !== null) params.department = facts.departmentId;
  if (facts.personId !== null) params.person = facts.personId;
  const data = await read(actor, '/crm/calendar-lead-facts', params);
  if (!Array.isArray(data) || data.length > facts.limit || !data.every(validRow)) return unavailable();
  return data.map(row => ({
    id: row.id,
    title: row.title,
    due_date: row.due_date,
    status: row.status,
    version: row.version,
    branch_id: row.branch_id,
    department_id: row.department_id,
    owner_name: row.owner_name,
  }));
}
