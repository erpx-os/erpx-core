import 'server-only';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeConfiguration, nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the native CRM sales-projection GET routes.
 *
 * The axum owner at GET
 * /api/v1/holdings/{slug}/crm/sales-projection/opportunity-counts and
 * .../open-opportunities executes the exact retired projection
 * statements (base, purchase-scoped or purchase-denied by tier) and
 * returns the exact retired rows in the `{data, context}` envelope.
 * This bridge carries no SQL, accepts no SQL from a caller and never
 * falls back to the retired TypeScript read: missing or invalid
 * configuration, an unregistered Holding or a malformed reply fails
 * closed with 503. Mirrors the sibling calendar lead-facts client
 * (`native-crm-calendar-lead-facts.ts`).
 */
type CrmSalesOpportunityCountsFacts = Readonly<{
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  customerIds: readonly string[];
}>;
type CrmSalesOpenOpportunitiesFacts = Readonly<{
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  customerId: string;
}>;
type CrmSalesOpportunityCountRow = Readonly<{ customer_id: string; count: number }>;
type CrmSalesOpenOpportunityRow = Readonly<{
  id: string;
  title: string;
  due_date: string;
  stage: string;
  close_date: string;
  expected_minor: number;
  currency: string;
}>;

const unavailable = (): never => {
  throw new ApiError(503, 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE', 'The native CRM sales-projection service is unavailable.');
};
const invalid = (): never => {
  throw new ApiError(422, 'CRM_SALES_PROJECTION_REQUEST_INVALID', 'Use one bounded CRM sales-projection read.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const byteLength = (v: string): number => new TextEncoder().encode(v).length;
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && byteLength(v) <= 200;
const optionalIdentifier = (v: unknown): v is string | null => v === null || identifier(v);
const controlFree = (v: string): boolean => !/[\u0000-\u001f\u007f]/.test(v);
const text = (v: unknown, max: number): v is string => typeof v === 'string' && byteLength(v) <= max && controlFree(v);
const nonNegative = (v: unknown): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0;

async function read(actor: WorkContext, path: string, params: Readonly<Record<string, string>>): Promise<unknown> {
  const config = nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG, unavailable);
  const holding = config.holdings.find(h =>
    h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId && h.companyId === actor.companyId);
  if (!holding) return unavailable();
  const cookie = (await headers()).get('cookie');
  if (!cookie) throw new ApiError(401, 'UNAUTHENTICATED', 'Sign in to read the CRM sales projection.');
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
    throw new ApiError(response.status, err?.code ?? 'CRM_NATIVE_SALES_PROJECTION_FAILED', err?.message ?? 'The native CRM sales-projection read was rejected.');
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

function validScope(facts: CrmSalesOpportunityCountsFacts | CrmSalesOpenOpportunitiesFacts): boolean {
  return optionalIdentifier(facts.branchId) && (facts.branchId === null || controlFree(facts.branchId)) &&
    optionalIdentifier(facts.departmentId) && (facts.departmentId === null || controlFree(facts.departmentId));
}

function validCountRow(value: unknown): value is CrmSalesOpportunityCountRow {
  return record(value) && identifier(value.customer_id) && controlFree(value.customer_id) &&
    nonNegative(value.count);
}

function validOpenRow(value: unknown): value is CrmSalesOpenOpportunityRow {
  return record(value) && identifier(value.id) && controlFree(value.id) &&
    text(value.title, 2000) &&
    identifier(value.due_date) && controlFree(value.due_date) &&
    identifier(value.stage) && controlFree(value.stage) &&
    identifier(value.close_date) && controlFree(value.close_date) &&
    nonNegative(value.expected_minor) &&
    identifier(value.currency) && controlFree(value.currency);
}

/** Read the CRM open-opportunity counts per customer from the native owner GET. */
export async function nativeCrmSalesOpportunityCounts(
  actor: WorkContext,
  facts: CrmSalesOpportunityCountsFacts,
): Promise<CrmSalesOpportunityCountRow[]> {
  if (!record(facts)) return invalid();
  if (Array.isArray(facts.customerIds) && facts.customerIds.length === 0) return [];
  if (!validFacts(actor, facts.companyId) || !validScope(facts) ||
      !Array.isArray(facts.customerIds) || facts.customerIds.length > 1024 ||
      !facts.customerIds.every(id => identifier(id) && controlFree(id) && !id.includes(',')) ||
      byteLength(facts.customerIds.join(',')) > 8192) {
    return invalid();
  }
  const params: Record<string, string> = {
    company: facts.companyId,
    customers: facts.customerIds.join(','),
  };
  if (facts.branchId !== null) params.branch = facts.branchId;
  if (facts.departmentId !== null) params.department = facts.departmentId;
  const data = await read(actor, '/crm/sales-projection/opportunity-counts', params);
  if (!Array.isArray(data) || data.length > facts.customerIds.length || !data.every(validCountRow)) return unavailable();
  return data.map(row => ({ customer_id: row.customer_id, count: row.count }));
}

/** Read the CRM open opportunities for one customer from the native owner GET. */
export async function nativeCrmSalesOpenOpportunities(
  actor: WorkContext,
  facts: CrmSalesOpenOpportunitiesFacts,
): Promise<CrmSalesOpenOpportunityRow[]> {
  if (!record(facts) || !validFacts(actor, facts.companyId) || !validScope(facts) ||
      !identifier(facts.customerId) || !controlFree(facts.customerId)) {
    return invalid();
  }
  const params: Record<string, string> = { company: facts.companyId, customer: facts.customerId };
  if (facts.branchId !== null) params.branch = facts.branchId;
  if (facts.departmentId !== null) params.department = facts.departmentId;
  const data = await read(actor, '/crm/sales-projection/open-opportunities', params);
  if (!Array.isArray(data) || data.length > 30 || !data.every(validOpenRow)) return unavailable();
  return data.map(row => ({
    id: row.id,
    title: row.title,
    due_date: row.due_date,
    stage: row.stage,
    close_date: row.close_date,
    expected_minor: row.expected_minor,
    currency: row.currency,
  }));
}

