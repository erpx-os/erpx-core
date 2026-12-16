import 'server-only';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeConfiguration, nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the native CRM collaboration-lead GET.
 *
 * The axum owner at GET /api/v1/holdings/{slug}/crm/collaboration-lead?id=...
 * executes the real SQL and returns the exact retired `{lead_id}` row (or
 * `null`) in the `{data, context}` envelope. This bridge carries no SQL,
 * accepts no SQL from a caller and never falls back to the retired
 * plan/execute read: missing or invalid configuration, an unregistered
 * Holding or a malformed reply fails closed with 503. Mirrors the sibling
 * workspace/detail client (`native-crm-workspace-detail.ts`).
 */
const unavailable = (): never => {
  throw new ApiError(503, 'CRM_NATIVE_COLLABORATION_LEAD_UNAVAILABLE', 'The native CRM collaboration-lead service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;

/** Read the lead behind one CRM activity from the native owner GET. */
export async function nativeCrmCollaborationLead(
  actor: WorkContext,
  recordId: string,
): Promise<{ lead_id: string } | null> {
  if (typeof recordId !== 'string' || !recordId || recordId.length > 200 || /[\u0000-\u001f\u007f]/.test(recordId)) {
    throw new ApiError(422, 'CRM_COLLAB_LEAD_REQUEST_INVALID', 'Use one bounded CRM collaboration-lead read.');
  }
  const config = nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG, unavailable);
  const holding = config.holdings.find(h =>
    h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId && h.companyId === actor.companyId);
  if (!holding) return unavailable();
  const cookie = (await headers()).get('cookie');
  if (!cookie) throw new ApiError(401, 'UNAUTHENTICATED', 'Sign in to read the CRM collaboration lead.');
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
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/crm/collaboration-lead`, config.privateBaseUrl);
  url.searchParams.set('id', recordId);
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
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    throw new ApiError(response.status, err?.code ?? 'CRM_NATIVE_COLLABORATION_LEAD_FAILED', err?.message ?? 'The native CRM collaboration-lead read was rejected.');
  }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!record(payload) || !record(payload.context) || !('data' in payload)) return unavailable();
  if (payload.data === null) return null;
  if (!record(payload.data) || !identifier(payload.data.lead_id)) return unavailable();
  return { lead_id: payload.data.lead_id };
}
