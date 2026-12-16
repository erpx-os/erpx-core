import "server-only";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { BusinessRuleError } from "@erpx/platform-shared-server/index";
import { configuredProductOrigin, productHostForHost, requestProductOrigin, ssoAudienceForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { consoleOrigin } from "@erpx/platform-runtime-ui/lib/erpx-hosts";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { createIdentitySessionAuthenticator } from "../adapters/native-session";
import { accountPreferenceKey } from "../adapters/account-preference-key";
import { nativeAccountProfile, parseAccountProfile } from "../adapters/account-profile-native";
import type { AccountPreferences, AccountProfile, AccountPreferenceSnapshot } from "../domain/account-preferences";

export type { AccountPreferences, AccountProfile, AccountPreferenceSnapshot };

type CommandConfiguration = Readonly<{ base: string; host: string; holdingSlug: string; timeoutMs: number }>;

/** The same private loopback transport configuration the native profile read
 * already uses. Missing or invalid configuration fails closed; there is no
 * TypeScript SQL, transaction or business fallback. */
function commandConfiguration(): CommandConfiguration {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG;
  if (raw === undefined)
    throw new ApiError(503, 'ACCOUNT_PREFERENCES_UNAVAILABLE', 'The native Account settings service is not configured.');
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; }
  catch { throw new ApiError(503, 'ACCOUNT_PREFERENCES_CONFIGURATION_INVALID', 'The native Account settings transport is misconfigured.'); }
  let base: URL;
  try { base = new URL(String(value.privateBaseUrl)); }
  catch { throw new ApiError(503, 'ACCOUNT_PREFERENCES_CONFIGURATION_INVALID', 'The native Account settings transport is misconfigured.'); }
  const timeoutMs = value.timeoutMs;
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    typeof value.host !== 'string' || value.host.length === 0 ||
    typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) ||
    !Number.isInteger(timeoutMs) || (timeoutMs as number) < 250 || (timeoutMs as number) > 30_000
  )
    throw new ApiError(503, 'ACCOUNT_PREFERENCES_CONFIGURATION_INVALID', 'The native Account settings transport is misconfigured.');
  return { base: base.origin, host: value.host, holdingSlug: value.holdingSlug, timeoutMs: timeoutMs as number };
}

/** Run the whole command on the native owner route: one transaction owns the
 * session authority, the user-row lock, the CAS, both writes, the deferred
 * constraint flush and the re-authorization. Only the rendered payload comes
 * back. */
async function saveNativePreference(
  command: "profile" | "preferences",
  host: string,
  origin: string,
  session: { userId: string; sessionId: string },
  audience: string | null,
  body: unknown,
): Promise<AccountProfile> {
  const config = commandConfiguration();
  const headers: Record<string, string> = {
    host: config.host,
    origin,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-user': session.userId,
    'x-erpx-context-session': session.sessionId,
    'x-erpx-preference-host': host,
  };
  if (audience !== null) headers['x-erpx-preference-audience'] = audience;
  const payload = JSON.stringify(body);
  if (new TextEncoder().encode(payload).length > 8192)
    throw new ApiError(413, 'REQUEST_TOO_LARGE', 'This request is too large.');
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/account/${command}`, config.base),
      { method: 'PATCH', headers, body: payload },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'ACCOUNT_PREFERENCES_UNAVAILABLE', 'The native Account settings service is unavailable.');
  }
  if (!response.ok) {
    const value = await response.json().catch(() => null) as { error?: { code?: string; message?: string } } | null;
    throw new ApiError(
      response.status,
      value?.error?.code ?? 'ACCOUNT_PREFERENCES_FAILED',
      value?.error?.message ?? 'Your account settings could not be saved.',
    );
  }
  const value = await response.json().catch(() => null) as { data?: unknown } | null;
  return parseAccountProfile(value?.data);
}

export async function accountProfileRequest(request: Request) {
  const responseHeaders = { "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer", "X-Content-Type-Options": "nosniff" };
  try {
    const origin = configuredProductOrigin("account");
    if (!origin || productHostForHost(request.headers.get("host")) !== "account") throw new ApiError(404, "NOT_FOUND", "Not found.");
    if (!["GET", "PATCH"].includes(request.method)) return new Response("Method not allowed", { status: 405, headers: { ...responseHeaders, Allow: "GET, PATCH" } });
    if (request.method === "PATCH" && request.headers.get("origin") !== origin) throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use ERPX Account to change your settings.");
    const session = await createIdentitySessionAuthenticator()(requestPublicOrigin(request), request.headers);
    if (!session) throw new ApiError(401, "SIGN_IN_REQUIRED", "Sign in to edit your account.");
    const expectedKey = new URL(request.url).searchParams.get("accountKey");
    if (expectedKey !== null && expectedKey !== accountPreferenceKey(session.user.id))
      throw new ApiError(409, "ACCOUNT_CONTEXT_CHANGED", "Your account changed. Reload before editing these settings.");
    if (request.method === "GET") {
      const profile = await nativeAccountProfile(session.user.id);
      return Response.json({ data: profile }, { headers: responseHeaders });
    }
    if (!request.headers.get("content-type")?.startsWith("application/json")) throw new ApiError(415, "JSON_REQUIRED", "Submit your account settings as JSON.");
    const body = await request.text();
    if (new TextEncoder().encode(body).length > 8192) throw new ApiError(413, "REQUEST_TOO_LARGE", "This request is too large.");
    let input: unknown;
    try { input = JSON.parse(body); } catch { throw new ApiError(422, "INVALID_JSON", "Submit valid account settings."); }
    const result = await saveNativePreference("profile", request.headers.get("host")!, origin,
      { userId: session.user.id, sessionId: session.session.id }, "account", input);
    return Response.json({ data: result }, { headers: responseHeaders });
  } catch (failure) {
    const error = failure instanceof BusinessRuleError ? new ApiError(failure.status, failure.code, failure.message) : failure;
    const response = errorResponse(error);
    for (const [key, value] of Object.entries(responseHeaders)) response.headers.set(key, value);
    return response;
  }
}

/** Personal preferences may be changed from the current owned host. Every
 * mutation stays on that host and carries the rendered account/version. */
export async function accountPreferencesRequest(request: Request) {
  const headers = { "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer", "X-Content-Type-Options": "nosniff" };
  try {
    const env = await runtimeEnv(), audience = productHostForHost(request.headers.get("host"));
    const origin = requestPublicOrigin(request);
    const known = [consoleOrigin()?.origin, new URL(env.BETTER_AUTH_URL).origin,
      ...[process.env.ERPX_FRONT_POS_ORIGIN, process.env.ERPX_FRONT_PMS_ORIGIN].filter((value): value is string => !!value).map(value => new URL(value).origin)];
    if (!(audience ? requestProductOrigin(audience,request.headers) === origin : known.includes(origin)) || new URL(origin).host !== request.headers.get("host"))
      throw new ApiError(404, "NOT_FOUND", "Not found.");
    if (!["GET", "PATCH"].includes(request.method)) return new Response("Method not allowed", { status: 405, headers: { ...headers, Allow: "GET, PATCH" } });
    if (request.method === "PATCH" && request.headers.get("origin") !== origin)
      throw new ApiError(403, "ORIGIN_FORBIDDEN", "Change these settings from the current application.");
    const session = await createIdentitySessionAuthenticator()(requestPublicOrigin(request), request.headers);
    if (!session) throw new ApiError(401, "SIGN_IN_REQUIRED", "Sign in to save your preferences.");
    const key = accountPreferenceKey(session.user.id);
    if (request.method === "GET") {
      const profile = await nativeAccountProfile(session.user.id);
      return Response.json({ data: { key, preference: profile.preferences } }, { headers });
    }
    if (!request.headers.get("content-type")?.startsWith("application/json")) throw new ApiError(415, "JSON_REQUIRED", "Submit valid preferences.");
    const body = await request.text();
    if (new TextEncoder().encode(body).length > 2048) throw new ApiError(413, "REQUEST_TOO_LARGE", "This request is too large.");
    let input: unknown;
    try { input = JSON.parse(body); } catch { throw new ApiError(422, "INVALID_JSON", "Submit valid preferences."); }
    const preference = (await saveNativePreference("preferences", request.headers.get("host")!, origin,
      { userId: session.user.id, sessionId: session.session.id }, ssoAudienceForHost(request.headers.get('host')), input)).preferences;
    return Response.json({ data: { key, preference } }, { headers });
  } catch (failure) {
    const error = failure instanceof BusinessRuleError ? new ApiError(failure.status, failure.code, failure.message) : failure;
    const response = errorResponse(error);
    for (const [key, value] of Object.entries(headers)) response.headers.set(key, value);
    return response;
  }
}