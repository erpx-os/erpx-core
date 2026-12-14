import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { z } from "zod";
import { boundedBody } from "@erpx/legal-server/public/legal/body";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";

export const dynamic = "force-dynamic";
type Context = { params: Promise<{ holdingSlug: string }> };
const headers = { "Cache-Control": "private, no-store" };
const inputSchema = z.object({
  pinnedIds: z.array(z.string().min(1).max(240)).max(6).nullable(),
  expectedVersion: z.number().int().nonnegative(),
}).strict();
type Config = { base: string; timeoutMs: number; holdings: { host: string; holdingSlug: string }[] };
/** Missing or invalid configuration fails closed; there is no TypeScript
 * fallback. The preference read/save runs on the native customer-portal
 * quick-access owner at its exact portal path. */
function configuration(): Config {
  const raw = process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG;
  if (raw === undefined) throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 'The native customer portal service is unavailable.');
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; } catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.'); }
  let base: URL;
  try { base = new URL(String(value.privateBaseUrl)); } catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.'); }
  const timeoutMs = value.timeoutMs;
  function invalid(): never { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.'); }
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || base.origin !== String(value.privateBaseUrl) || base.username || base.password ||
    !Number.isInteger(timeoutMs) || (timeoutMs as number) < 250 || (timeoutMs as number) > 30_000) invalid();
  let holdings: Config['holdings'];
  if (value.holdings !== undefined) {
    if (!Array.isArray(value.holdings) || !value.holdings.length || value.holdings.length > 64) invalid();
    const hosts = new Set<string>(), slugs = new Set<string>();
    holdings = value.holdings.map(holding => {
      if (!holding || typeof holding !== 'object' || Array.isArray(holding)) invalid();
      const entry = holding as Record<string, unknown>; let origin: URL;
      try { origin = new URL(String(entry.origin)); } catch { invalid(); }
      if (origin.protocol !== 'https:' || origin.origin !== entry.origin || origin.username || origin.password || typeof entry.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(entry.holdingSlug) || typeof entry.holdingId !== 'string' || !entry.holdingId || hosts.has(origin.host) || slugs.has(entry.holdingSlug as string)) invalid();
      hosts.add(origin.host); slugs.add(entry.holdingSlug as string);
      return { host: origin.host, holdingSlug: entry.holdingSlug as string };
    });
  } else {
    if (typeof value.host !== 'string' || value.host.length === 0 || typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug)) invalid();
    holdings = [{ host: value.host as string, holdingSlug: value.holdingSlug as string }];
  }
  return { base: base.origin, timeoutMs: timeoutMs as number, holdings };
}
/** The retired transport re-validated the preference reply: null pins, or at
 * most six unique non-empty pins of at most 200 UTF-16 units, and a
 * non-negative safe-integer version. An invalid reply fails closed. */
function preference(data: unknown): { pinnedIds: string[] | null; version: number } {
  const invalid = () => { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID', 'The native customer portal reply was invalid.'); };
  if (!data || typeof data !== 'object' || Array.isArray(data)) invalid();
  const row = data as { pinnedIds?: unknown; version?: unknown };
  let pinnedIds: string[] | null;
  if (row.pinnedIds === null) pinnedIds = null;
  else if (Array.isArray(row.pinnedIds) && row.pinnedIds.length <= 6 && row.pinnedIds.every(id => typeof id === 'string' && id.length > 0 && id.length <= 200) && new Set(row.pinnedIds).size === row.pinnedIds.length) pinnedIds = row.pinnedIds as string[];
  else return invalid();
  if (!Number.isSafeInteger(row.version) || (row.version as number) < 0) invalid();
  return { pinnedIds, version: row.version as number };
}
async function nativeQuickAccess(request: Request, holdingSlug: string, method: 'GET' | 'POST', body?: string, key?: string) {
  const config = configuration();
  const target = config.holdings.find(h => h.holdingSlug === holdingSlug);
  if (!target) throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 'The native customer portal transport is misconfigured.');
  const out: Record<string, string> = { host: target.host, accept: 'application/json', 'cache-control': 'no-cache' };
  const origin = request.headers.get('origin'); if (origin) out.origin = origin;
  const cookie = request.headers.get('cookie'); if (cookie) out.cookie = cookie;
  if (key) out['idempotency-key'] = key;
  if (body !== undefined) out['content-type'] = 'application/json';
  let response: Response;
  try { response = await nativeRequest(new URL(`/api/customer-portal/${encodeURIComponent(target.holdingSlug)}/quick-access`, config.base), { method, headers: out, body }, config.timeoutMs); }
  catch { throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 'The native customer portal service is unavailable.'); }
  if (!response.ok) {
    const value = await response.json().catch(() => null) as { error?: { code?: string; message?: string } } | null;
    throw new ApiError(response.status, value?.error?.code ?? 'NATIVE_CUSTOMER_PORTAL_FAILED', value?.error?.message ?? 'The native customer portal service is unavailable.');
  }
  const value = await response.json().catch(() => null) as { data?: unknown } | null;
  if (!value || typeof value !== 'object' || Array.isArray(value) || !('data' in value)) throw new ApiError(503, 'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID', 'The native customer portal reply was invalid.');
  return preference(value.data);
}

export async function GET(request: Request, context: Context) {
  try {
    const { holdingSlug } = await context.params;
    return Response.json(canonicalDestinationLinks({ data: await nativeQuickAccess(request, holdingSlug, 'GET') }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}

export async function POST(request: Request, context: Context) {
  try {
    if (request.headers.get("origin") !== requestPublicOrigin(request))
      throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    const requestKey = request.headers.get("Idempotency-Key");
    if (!requestKey) throw new ApiError(422, "COMMAND_KEY_REQUIRED", "A command key is required.");
    let raw: unknown;
    try {
      raw = JSON.parse(new TextDecoder().decode(await boundedBody(request, 4096)));
    } catch (error) {
      if (error instanceof SyntaxError) throw new ApiError(422, "INVALID_JSON", "Invalid JSON.");
      throw error;
    }
    const { pinnedIds, expectedVersion } = inputSchema.parse(raw);
    const { holdingSlug } = await context.params;
    return Response.json(canonicalDestinationLinks({ data: await nativeQuickAccess(request, holdingSlug, 'POST', JSON.stringify({ pinnedIds, expectedVersion }), requestKey) }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}
