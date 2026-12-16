import { randomUUID } from 'node:crypto';
import { env } from '../runtime-env';

// Real verified Account -> Portal SSO account, ported from
// tests/integration/customer_authority/customer-access.test.ts:329-334
// (and :326-328 for the cookie/session plumbing). No fabricated session:
// the returned cookie is the product SSO cookie the portal route accepts.
const accountOrigin = 'https://account-dev-erpx.jesadakorn.com';
const productOrigin = 'https://portal-dev-erpx.jesadakorn.com';
const password = 'Fictional-customer-preview-2026!';

function portalRequest(origin: string, path: string, cookie = '', method = 'GET', body?: unknown) {
  return new Request(origin + path, { method, headers: { host: new URL(origin).host, origin, cookie, 'content-type': 'application/json' }, ...(body ? { body: JSON.stringify(body) } : {}) });
}
function cookiesOf(response: Response) { return response.headers.getSetCookie().map(value => value.split(';')[0]).join('; '); }
function fail(message: string, code?: string, status?: number): never {
  const error = new Error(message) as Error & { code?: string; status?: number };
  if (code) error.code = code;
  if (status) error.status = status;
  throw error;
}
async function signIn(email: string) {
  const { nativeAccountHttp } = await import('@erpx/identity-access-server/public/native-account-http');
  const response = await nativeAccountHttp(portalRequest(accountOrigin, '/api/auth/sign-in/email', '', 'POST', { email, password }));
  if (response.status !== 200) fail(`Portal account sign-in failed: ${response.status}`, 'PORTAL_ACCOUNT_SIGN_IN_FAILED', response.status);
  return cookiesOf(response);
}
async function accountSession(origin: string, cookie: string) {
  const { nativeAccountHttp } = await import('@erpx/identity-access-server/public/native-account-http');
  const value = await nativeAccountHttp(portalRequest(origin, '/api/auth/get-session', cookie)).then(r => r.json()).catch(() => null) as { session: { id: string }; user: { id: string; emailVerified: boolean } } | null;
  if (!value?.session || !value.user) fail('Normal verified Portal SSO required');
  return value;
}

export async function normalPortalAccount(email?: string) {
  process.env.ERPX_ENVIRONMENT = 'local';
  process.env.ERPX_PRODUCT_ENVIRONMENT = 'development';
  process.env.ERPX_PRODUCT_ROUTING = 'enabled';
  process.env.ERPX_PRODUCT_SSO = 'enabled';
  const { hashPassword } = await import('better-auth/crypto');
  const { nativeTestSsoRequest } = await import('../native-account-sso');
  const userId = randomUUID(), address = email ?? `${userId}@example.test`, now = Date.now();
  await env.CONTROL_DB.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId, 'Fictional verified customer', address, now, now).run();
  await env.CONTROL_DB.prepare('INSERT INTO account(id,"accountId","providerId","userId",password,issuer,"createdAt","updatedAt") VALUES(?,?,\'credential\',?,?,\'local:credential\',?,?)').bind(randomUUID(), userId, userId, await hashPassword(password), now, now).run();
  const accountCookie = await signIn(address), central = await accountSession(accountOrigin, accountCookie);
  if (!central.user.emailVerified) fail('Normal verified Portal SSO required', 'CUSTOMER_EMAIL_UNVERIFIED', 403);
  const start = await nativeTestSsoRequest(portalRequest(productOrigin, '/sso/start?next=%2F'), 'start');
  if (start.status !== 303) fail(`Portal SSO start failed: ${start.status}`, 'PORTAL_SSO_START_FAILED', start.status);
  const authorizeUrl = new URL(start.headers.get('location')!), authorize = await nativeTestSsoRequest(portalRequest(accountOrigin, authorizeUrl.pathname + authorizeUrl.search, accountCookie), 'authorize');
  if (authorize.status !== 303) fail(`Portal SSO authorize failed: ${authorize.status}`, 'PORTAL_SSO_AUTHORIZE_FAILED', authorize.status);
  const callbackUrl = new URL(authorize.headers.get('location')!), callback = await nativeTestSsoRequest(portalRequest(productOrigin, callbackUrl.pathname + callbackUrl.search, cookiesOf(start)), 'callback');
  if (callback.status !== 303) fail(`Portal SSO callback failed: ${callback.status}`, 'PORTAL_SSO_CALLBACK_FAILED', callback.status);
  const cookie = cookiesOf(callback), product = await accountSession(productOrigin, cookie);
  if (product.user.id !== userId) fail('Normal verified Portal SSO required');
  return { userId, email: address, cookie, accountCookie, sessionId: product.session.id, parentSessionId: central.session.id };
}

export async function postCustomerPortalCommand(account: { cookie: string }, payload: unknown, command: string) {
  const raw = process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG;
  if (!raw) fail('The native customer portal service is unavailable.', 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 503);
  let config: { privateBaseUrl?: unknown; host?: unknown; holdingSlug?: unknown; timeoutMs?: unknown; holdings?: { origin?: unknown; holdingSlug?: unknown }[] };
  try { config = JSON.parse(raw!) as typeof config; }
  catch { fail('The native customer portal transport is misconfigured.', 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 503); }
  const slug = String(config!.holdingSlug ?? config!.holdings?.[0]?.holdingSlug ?? '');
  const holding = config!.holdings?.find(entry => String(entry.holdingSlug) === slug);
  const host = String(config!.host ?? (holding?.origin ? new URL(String(holding.origin)).host : ''));
  const base = String(config!.privateBaseUrl ?? '');
  const timeoutMs = Number(config!.timeoutMs);
  if (!base || !slug || slug === 'undefined' || !host || !Number.isInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30_000) fail('The native customer portal transport is misconfigured.', 'NATIVE_CUSTOMER_PORTAL_CONFIGURATION_INVALID', 503);
  const { nativeRequest } = await import('@erpx/platform-runtime-server/public/native-http');
  let response: Response;
  try {
    response = await nativeRequest(new URL(`/api/customer-portal/${encodeURIComponent(slug)}`, base), {
      method: 'POST',
      headers: { host, origin: `https://${host}`, accept: 'application/json', cookie: account.cookie, 'content-type': 'application/json', 'idempotency-key': command },
      body: JSON.stringify(payload),
    }, timeoutMs!);
  } catch { fail('The native customer portal service is unavailable.', 'NATIVE_CUSTOMER_PORTAL_UNAVAILABLE', 503); }
  if (!response.ok) {
    const value = await response.json().catch(() => null) as { error?: { code?: string; message?: string } } | null;
    fail(value?.error?.message ?? 'The native customer portal service is unavailable.', value?.error?.code ?? 'NATIVE_CUSTOMER_PORTAL_FAILED', response.status);
  }
  const value = await response.json().catch(() => null) as { data?: unknown } | null;
  if (!value || typeof value !== 'object' || !('data' in value)) fail('The native customer portal reply was invalid.', 'NATIVE_CUSTOMER_PORTAL_RESPONSE_INVALID', 503);
  return value.data;
}
