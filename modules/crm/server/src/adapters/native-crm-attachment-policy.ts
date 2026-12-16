import 'server-only';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeConfiguration, nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the native CRM attachment-policy GET routes.
 *
 * The axum owner at GET /api/v1/holdings/{slug}/crm/attachment-policy/account
 * and .../opportunity executes the exact retired policy statements and
 * returns the exact retired row (or `null`) in the `{data, context}`
 * envelope. This bridge carries no SQL, accepts no SQL from a caller and
 * never falls back to the retired TypeScript read: missing or invalid
 * configuration, an unregistered Holding or a malformed reply fails closed
 * with 503. Mirrors the sibling collaboration-lead client
 * (`native-crm-collaboration-lead.ts`).
 */
type CrmAttachmentAccountPolicyFacts = Readonly<{
  targetId: string;
  companyId: string;
  branchId: string | null;
  userId: string;
  departmentId: string | null;
}>;
type CrmAttachmentOpportunityPolicyFacts = Readonly<{
  targetId: string;
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
}>;
type CrmAttachmentAccountPolicyRow = Readonly<{ company_id: string; version: number }>;
type CrmAttachmentOpportunityPolicyRow = Readonly<{
  company_id: string;
  branch_id: string;
  department_id: string | null;
  owner_id: string;
  version: number;
  owner_eligible: number;
}>;

const unavailable = (): never => {
  throw new ApiError(503, 'CRM_NATIVE_ATTACHMENT_POLICY_UNAVAILABLE', 'The native CRM attachment-policy service is unavailable.');
};
const invalid = (): never => {
  throw new ApiError(422, 'CRM_ATTACHMENT_POLICY_REQUEST_INVALID', 'Use one bounded CRM attachment-policy read.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;
const optionalIdentifier = (v: unknown): v is string | null => v === null || identifier(v);
const controlFree = (v: string): boolean => !/[\u0000-\u001f\u007f]/.test(v);
const versionValue = (v: unknown): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0;

async function read(actor: WorkContext, path: string, params: Readonly<Record<string, string>>): Promise<unknown> {
  const config = nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG, unavailable);
  const holding = config.holdings.find(h =>
    h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId && h.companyId === actor.companyId);
  if (!holding) return unavailable();
  const cookie = (await headers()).get('cookie');
  if (!cookie) throw new ApiError(401, 'UNAUTHENTICATED', 'Sign in to read the CRM attachment policy.');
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
    throw new ApiError(response.status, err?.code ?? 'CRM_NATIVE_ATTACHMENT_POLICY_FAILED', err?.message ?? 'The native CRM attachment-policy read was rejected.');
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

/** Read the CRM account attachment-policy row from the native owner GET. */
export async function nativeCrmAttachmentAccountPolicy(
  actor: WorkContext,
  facts: CrmAttachmentAccountPolicyFacts,
): Promise<CrmAttachmentAccountPolicyRow | null> {
  if (!record(facts) || !identifier(facts.targetId) || !controlFree(facts.targetId) ||
      !validFacts(actor, facts.companyId) || !identifier(facts.userId) || !controlFree(facts.userId) ||
      !optionalIdentifier(facts.branchId) || (facts.branchId !== null && !controlFree(facts.branchId)) ||
      !optionalIdentifier(facts.departmentId) || (facts.departmentId !== null && !controlFree(facts.departmentId))) {
    return invalid();
  }
  const params: Record<string, string> = { id: facts.targetId, company: facts.companyId, user: facts.userId };
  if (facts.branchId !== null) params.branch = facts.branchId;
  if (facts.departmentId !== null) params.department = facts.departmentId;
  const data = await read(actor, '/crm/attachment-policy/account', params);
  if (data === null) return null;
  if (!record(data) || !identifier(data.company_id) || !versionValue(data.version)) return unavailable();
  return { company_id: data.company_id, version: data.version };
}

/** Read the CRM opportunity attachment-policy row from the native owner GET. */
export async function nativeCrmAttachmentOpportunityPolicy(
  actor: WorkContext,
  facts: CrmAttachmentOpportunityPolicyFacts,
): Promise<CrmAttachmentOpportunityPolicyRow | null> {
  if (!record(facts) || !identifier(facts.targetId) || !controlFree(facts.targetId) ||
      !validFacts(actor, facts.companyId) ||
      !optionalIdentifier(facts.branchId) || (facts.branchId !== null && !controlFree(facts.branchId)) ||
      !optionalIdentifier(facts.departmentId) || (facts.departmentId !== null && !controlFree(facts.departmentId))) {
    return invalid();
  }
  const params: Record<string, string> = { id: facts.targetId, company: facts.companyId };
  if (facts.branchId !== null) params.branch = facts.branchId;
  if (facts.departmentId !== null) params.department = facts.departmentId;
  const data = await read(actor, '/crm/attachment-policy/opportunity', params);
  if (data === null) return null;
  if (!record(data) || !identifier(data.company_id) || !identifier(data.branch_id) ||
      !optionalIdentifier(data.department_id) || (data.department_id !== null && !controlFree(data.department_id)) ||
      !identifier(data.owner_id) || !versionValue(data.version) ||
      (data.owner_eligible !== 0 && data.owner_eligible !== 1)) return unavailable();
  return {
    company_id: data.company_id,
    branch_id: data.branch_id,
    department_id: data.department_id,
    owner_id: data.owner_id,
    version: data.version,
    owner_eligible: data.owner_eligible,
  };
}
