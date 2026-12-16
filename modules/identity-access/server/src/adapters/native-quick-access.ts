import 'server-only';
import { ssoAudienceForHost } from '@erpx/platform-runtime-ui/lib/product-hosts';
import { currentSession } from '@erpx/identity-access-server/adapters/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';

type QuickAccessPreference = { pinnedIds: string[] | null; version: number };
export type QuickAccessChange = { pinnedIds: string[] | null; expectedVersion: number; requestKey: string };
type NativePreferenceScope = { surface: string; contextKey: string; availableIds: string[] };
type CommandConfiguration = Readonly<{ base: string; host: string; holdingSlug: string; timeoutMs: number }>;

/** The same private loopback transport configuration the native Account
 * profile command already uses. Missing or invalid configuration fails closed;
 * there is no TypeScript SQL, transaction or business fallback. */
function commandConfiguration(): CommandConfiguration {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG;
  if (raw === undefined)
    throw new ApiError(503, 'SESSION_PREFERENCE_UNAVAILABLE', 'Personal preferences require their native session transaction.');
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; }
  catch { throw new ApiError(503, 'SESSION_PREFERENCE_CONFIGURATION_INVALID', 'The native personal preference transport is misconfigured.'); }
  let base: URL;
  try { base = new URL(String(value.privateBaseUrl)); }
  catch { throw new ApiError(503, 'SESSION_PREFERENCE_CONFIGURATION_INVALID', 'The native personal preference transport is misconfigured.'); }
  const timeoutMs = value.timeoutMs;
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    typeof value.host !== 'string' || value.host.length === 0 ||
    typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) ||
    !Number.isInteger(timeoutMs) || (timeoutMs as number) < 250 || (timeoutMs as number) > 30_000
  )
    throw new ApiError(503, 'SESSION_PREFERENCE_CONFIGURATION_INVALID', 'The native personal preference transport is misconfigured.');
  return { base: base.origin, host: value.host, holdingSlug: value.holdingSlug, timeoutMs: timeoutMs as number };
}

/** Byte-identical successor of the retired `quickAccessPreferenceSchema` pins. */
function pinned(value: unknown): string[] | null | undefined {
  if (value === null) return null;
  if (!Array.isArray(value) || value.length > 6) return undefined;
  const ids: string[] = [];
  for (const item of value) {
    if (typeof item !== 'string' || !item || item.length > 200 || ids.includes(item)) return undefined;
    ids.push(item);
  }
  return ids;
}

/** Run the whole personal picker command on the native owner route: one
 * transaction owns the session lock, the session authority, the CAS, the
 * preference and receipt writes, the deferred constraint flush and the second
 * authorization. Only the rendered payload comes back. */
export async function callNativeSessionPreference(
  host: string | null,
  origin: string | null,
  audience: string | null,
  actor: { userId: string; sessionId: string },
  scope: NativePreferenceScope,
  change?: QuickAccessChange,
): Promise<QuickAccessPreference> {
  const config = commandConfiguration();
  const headers: Record<string, string> = {
    host: config.host, accept: 'application/json', 'content-type': 'application/json', 'cache-control': 'no-cache',
    'x-erpx-context-user': actor.userId, 'x-erpx-context-session': actor.sessionId, 'x-erpx-preference-host': host ?? '',
  };
  if (origin) headers.origin = origin;
  if (audience !== null) headers['x-erpx-preference-audience'] = audience;
  const payload = JSON.stringify(change === undefined ? scope : { ...scope, pinnedIds: change.pinnedIds, expectedVersion: change.expectedVersion, requestKey: change.requestKey });
  if (new TextEncoder().encode(payload).length > 8192) throw new ApiError(413, 'REQUEST_TOO_LARGE', 'This request is too large.');
  const path = `/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/account/session-preferences${change === undefined ? '/read' : ''}`;
  let response: Response;
  try {
    response = await nativeRequest(new URL(path, config.base), { method: change === undefined ? 'POST' : 'PATCH', headers, body: payload }, config.timeoutMs);
  } catch { throw new ApiError(503, 'SESSION_PREFERENCE_UNAVAILABLE', 'Personal preferences require their native session transaction.'); }
  if (!response.ok) {
    const value = await response.json().catch(() => null) as { error?: { code?: string; message?: string } } | null;
    throw new ApiError(response.status, value?.error?.code ?? 'SESSION_PREFERENCE_FAILED', value?.error?.message ?? 'Your personal shortcuts could not be saved.');
  }
  const value = await response.json().catch(() => null) as { data?: unknown } | null;
  const data = value?.data;
  if (!data || typeof data !== 'object' || Array.isArray(data)) throw new ApiError(503, 'SESSION_PREFERENCE_UNAVAILABLE', 'The native personal preference reply was invalid.');
  const row = data as { pinnedIds?: unknown; version?: unknown }, ids = pinned(row.pinnedIds);
  if (ids === undefined || !Number.isSafeInteger(row.version) || (row.version as number) < 0)
    throw new ApiError(503, 'SESSION_PREFERENCE_UNAVAILABLE', 'The native personal preference reply was invalid.');
  return { pinnedIds: ids, version: row.version as number } satisfies QuickAccessPreference;
}

/** SSR/read entry. The current request already authenticated the Account
 * session; the native command re-authorizes it inside the Control transaction
 * and owns the preference read. Missing configuration fails closed. */
export async function readNativeQuickAccessPreferenceForRequest(
  surface: string,
  contextKey: string,
  availableIds: string[] = [],
): Promise<QuickAccessPreference> {
  const { session, requestHeaders } = await currentSession();
  const host = requestHeaders.get('host');
  if (!host) throw new ApiError(503, 'SESSION_PREFERENCE_UNAVAILABLE', 'Personal preferences require their native session transaction.');
  const origin = requestHeaders.get('origin') ?? `https://${host}`;
  return callNativeSessionPreference(host, origin, ssoAudienceForHost(host),
    { userId: session.user.id, sessionId: session.session.id }, { surface, contextKey, availableIds });
}
