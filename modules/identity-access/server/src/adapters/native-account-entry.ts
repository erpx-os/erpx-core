import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { AccountWorkContext } from '@erpx/identity-access-ui/lib/account-work-context';

/**
 * Strict fail-closed transport for the five Account entry routes
 * (`POST /api/v1/join`, `GET|POST /api/v1/account/quick-access/{area}`,
 * `GET|POST /api/v1/account/iam/{...path}`,
 * `GET /api/v1/account/work-context`,
 * `GET|POST /api/v1/front-access/quick-access`), mirroring the mounted
 * Legal portal and customer portal bridges. The native
 * `account_entry_http` routers own host/origin/key/body guards, session
 * resolution and every owner unit; this bridge emits no SQL, computes no
 * picker scope and has no TypeScript fallback. Missing or malformed
 * configuration, an unregistered Host, a transport failure or a drifted
 * reply all fail closed.
 *
 * Configuration contract (`ERPX_NATIVE_ACCOUNT_ENTRY_CONFIG`, published
 * by composition when it mounts the five routers):
 * `{ privateBaseUrl, timeoutMs, join: [{origin}], accountQuickAccess:
 * [{origin}], iam: [{origin}], workContext: [{origin}],
 * frontQuickAccess: [{origin}] }` — one exact-origin target list per
 * native router, mirroring its registered Host targets.
 */
type Target = { host: string; origin: string };
type Family = 'join' | 'accountQuickAccess' | 'iam' | 'workContext' | 'frontQuickAccess';
type Settings = { base: string; timeoutMs: number } & Record<Family, Target[]>;
type Change = { pinnedIds: string[] | null; expectedVersion: number; requestKey: string };
type Preference = { pinnedIds: string[] | null; version: number };

const unavailable = () => new ApiError(503, 'NATIVE_ACCOUNT_ENTRY_UNAVAILABLE', 'The native Account entry service is unavailable.');
const invalidConfig = () => new ApiError(503, 'NATIVE_ACCOUNT_ENTRY_CONFIGURATION_INVALID', 'The native Account entry transport is misconfigured.');
const invalidReply = () => new ApiError(503, 'NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID', 'The native Account entry reply was invalid.');
const frontUnavailable = () => new ApiError(404, 'NOT_FOUND', 'This Front picker is unavailable.');
const row = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown, max = 1024): v is string => typeof v === 'string' && v.length > 0 && v.length <= max;
const safe = (v: unknown, min: number): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v >= min;

function targets(value: unknown): Target[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length < 1 || value.length > 64) throw invalidConfig();
  const hosts = new Set<string>();
  const out: Target[] = [];
  for (const entry of value) {
    if (!row(entry)) throw invalidConfig();
    let u: URL;
    try { u = new URL(String(entry.origin)); } catch { throw invalidConfig(); }
    if (u.protocol !== 'https:' || String(entry.origin) !== u.origin || u.username || u.password || hosts.has(u.host)) throw invalidConfig();
    hosts.add(u.host);
    out.push({ host: u.host, origin: u.origin });
  }
  return out;
}

function settings(): Settings {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_ENTRY_CONFIG;
  if (raw === undefined) throw unavailable();
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; } catch { throw invalidConfig(); }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw invalidConfig();
  let base: URL;
  try { base = new URL(String(value.privateBaseUrl)); } catch { throw invalidConfig(); }
  const timeoutMs = value.timeoutMs;
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port || base.username || base.password ||
      base.origin !== String(value.privateBaseUrl) || !Number.isInteger(timeoutMs) || (timeoutMs as number) < 250 || (timeoutMs as number) > 30_000) throw invalidConfig();
  return {
    base: base.origin, timeoutMs: timeoutMs as number,
    join: targets(value.join), accountQuickAccess: targets(value.accountQuickAccess),
    iam: targets(value.iam), workContext: targets(value.workContext), frontQuickAccess: targets(value.frontQuickAccess),
  };
}

async function fail(response: Response) {
  const value = await response.json().catch(() => null) as { error?: { code?: unknown; message?: unknown } } | null;
  const code = typeof value?.error?.code === 'string' && value.error.code ? value.error.code : 'NATIVE_ACCOUNT_ENTRY_FAILED';
  const message = typeof value?.error?.message === 'string' && value.error.message ? value.error.message : 'The native Account entry service is unavailable.';
  throw new ApiError(response.status, code, message);
}

function targetFor(request: Request, family: Family): Target {
  const config = settings();
  const list = config[family];
  if (!list.length) throw invalidConfig();
  const host = request.headers.get('host');
  const target = list.find(t => t.host === host);
  if (!target) throw family === 'frontQuickAccess' ? frontUnavailable() : new ApiError(404, 'NOT_FOUND', 'Not found.');
  return target;
}

function forwardHeaders(request: Request, target: Target, key?: string, body?: string | Uint8Array): Record<string, string> {
  const out: Record<string, string> = { host: target.host, accept: 'application/json', 'cache-control': 'no-cache' };
  const origin = request.headers.get('origin'); if (origin) out.origin = origin;
  const cookie = request.headers.get('cookie'); if (cookie) out.cookie = cookie;
  if (key) out['idempotency-key'] = key;
  if (body !== undefined) out['content-type'] = 'application/json';
  return out;
}

async function call(request: Request, family: Family, path: string, method: 'GET' | 'POST', body?: string | Uint8Array, key?: string): Promise<unknown> {
  const config = settings();
  const target = targetFor(request, family);
  let response: Response;
  try { response = await nativeRequest(new URL(path, config.base), { method, headers: forwardHeaders(request, target, key, body), body }, config.timeoutMs); }
  catch { throw unavailable(); }
  if (!response.ok) await fail(response);
  let value: unknown;
  try { value = await response.json(); } catch { throw invalidReply(); }
  if (!row(value) || !('data' in value)) throw invalidReply();
  return (value as { data: unknown }).data;
}

/** Preference pin shared by both picker families: exact keys, a safe
 * non-negative version and null or at most six pins of 1..200 UTF-16
 * units. Uniqueness is an account quick-access rule only; the Front
 * schema never required it. */
function preference(value: unknown, unique: boolean): Preference {
  if (!row(value) || Object.keys(value).sort().join(',') !== 'pinnedIds,version' || !safe(value.version, 0)) throw invalidReply();
  const pins = value.pinnedIds;
  if (pins === null) return { pinnedIds: null, version: value.version };
  if (!Array.isArray(pins) || pins.length > 6 || !pins.every(id => typeof id === 'string' && id.length >= 1 && id.length <= 200)) throw invalidReply();
  if (unique && new Set(pins).size !== pins.length) throw invalidReply();
  return { pinnedIds: pins as string[], version: value.version };
}

/** Join (POST /api/v1/join): the route keeps the `betaBody` origin/body
 * guards and the exact holding/token schema; the native backend owns the
 * session, verified-email, Holding binding and acceptance. The reply is
 * the acceptance payload the retained route wrapped, pinned to an object. */
export async function nativeAccountJoin(request: Request, input: { holding: string; token: string }) {
  const data = await call(request, 'join', '/api/v1/join', 'POST', JSON.stringify(input));
  if (!row(data)) throw invalidReply();
  return data;
}

/** Account quick-access read or save. The route keeps the area, key and
 * strict body guards; the native backend owns the session, the
 * workspace/work-role scope for `from`, and the preference transaction. */
export async function nativeAccountQuickAccess(request: Request, area: string, opts: { from?: string | null; change?: Change }) {
  const query = opts.from ? `?from=${encodeURIComponent(opts.from)}` : '';
  const path = `/api/v1/account/quick-access/${encodeURIComponent(area)}${query}`;
  const data = opts.change === undefined
    ? await call(request, 'accountQuickAccess', path, 'GET')
    : await call(request, 'accountQuickAccess', path, 'POST', JSON.stringify({ pinnedIds: opts.change.pinnedIds, expectedVersion: opts.change.expectedVersion }), opts.change.requestKey);
  return preference(data, true);
}

/** Front picker read or save. The route keeps the exact-origin and key
 * guards; the native backend resolves the Front app from the registered
 * Host and owns the session, company scope and preference transaction. */
export async function nativeFrontQuickAccess(request: Request, change?: Change) {
  const data = change === undefined
    ? await call(request, 'frontQuickAccess', '/api/v1/front-access/quick-access', 'GET')
    : await call(request, 'frontQuickAccess', '/api/v1/front-access/quick-access', 'POST', JSON.stringify({ pinnedIds: change.pinnedIds, expectedVersion: change.expectedVersion }), change.requestKey);
  return preference(data, false);
}

function iamPath(joined: string): string {
  return joined ? `/api/v1/account/iam/${joined.split('/').map(encodeURIComponent).join('/')}` : '/api/v1/account/iam';
}

/** Account IAM reads: `emergency/active` (pinned to an object) and the
 * Account-audience security seed default (pinned to the exact seed
 * fields the retained route assembled). Audience refusal is native-side. */
export async function nativeAccountIamRead(request: Request, joined: string) {
  const data = await call(request, 'iam', iamPath(joined), 'GET');
  if (joined === 'emergency/active') {
    if (!row(data)) throw invalidReply();
    return data;
  }
  if (!row(data) || typeof data.mfaEnabled !== 'boolean' || !Array.isArray(data.sessions) || !text(data.currentSessionId)) throw invalidReply();
  return data;
}

/** Account IAM writes after the route's same-origin guard and bounded
 * JSON parse: emergency activate/revoke carry the parsed input and the
 * raw key header (absent stays absent; the native router defaults it to
 * empty and the owner validates); sessions/revoke is pinned to the exact
 * `{revoked:true}` receipt the retained route returned. Unknown paths
 * never reach the pin: the native router answers 404 through fail(). */
export async function nativeAccountIamPost(request: Request, joined: string, input: unknown, key: string | null) {
  const data = await call(request, 'iam', iamPath(joined), 'POST', JSON.stringify(input), key ?? undefined);
  if (joined === 'sessions/revoke') {
    if (!row(data) || Object.keys(data).sort().join(',') !== 'revoked' || data.revoked !== true) throw invalidReply();
    return data;
  }
  if (joined === 'emergency/activate' || joined === 'emergency/revoke') {
    if (!row(data)) throw invalidReply();
    return data;
  }
  throw invalidReply();
}

/** MFA passthrough sibling: forwards method, raw bounded body and the
 * session headers to the native IAM router and returns its reply
 * verbatim (success envelope, owner error, or the empty 405), exactly
 * like the retired same-origin passthrough. No same-origin guard here:
 * the route keeps that branch guard-free and the native MFA owner
 * authenticates. */
export async function nativeAccountIamMfa(request: Request, joined: string, method: 'GET' | 'POST', body?: Uint8Array) {
  const config = settings();
  const target = targetFor(request, 'iam');
  const out = forwardHeaders(request, target, request.headers.get('idempotency-key') ?? undefined, body);
  let response: Response;
  try { response = await nativeRequest(new URL(iamPath(joined), config.base), { method, headers: out, body }, config.timeoutMs); }
  catch { throw unavailable(); }
  return response;
}

const WORK_CONTEXT_KEYS = ['assignments', 'assignmentId', 'canManageErpx', 'canUseWorkspace', 'choices', 'context', 'current', 'from', 'problem', 'requiresWorkspaceSelection', 'revision', 'sameWorkspace', 'status', 'user'];
const WORK_CONTEXT_REQUIRED = ['assignments', 'assignmentId', 'canManageErpx', 'canUseWorkspace', 'choices', 'context', 'from', 'requiresWorkspaceSelection', 'revision', 'sameWorkspace', 'status', 'user'];
function workContext(value: unknown): AccountWorkContext {
  if (!row(value)) throw invalidReply();
  const keys = Object.keys(value);
  if (keys.some(k => !WORK_CONTEXT_KEYS.includes(k)) || WORK_CONTEXT_REQUIRED.some(k => !keys.includes(k))) throw invalidReply();
  const user = value.user;
  if (!row(user) || !text(user.id) || !text(user.name) || !text(user.email)) throw invalidReply();
  if (!text(value.from, 2000)) throw invalidReply();
  if (!['ready', 'role-required', 'workspace-required', 'forbidden'].includes(value.status as string)) throw invalidReply();
  for (const flag of ['sameWorkspace', 'canUseWorkspace', 'requiresWorkspaceSelection', 'canManageErpx']) if (typeof value[flag] !== 'boolean') throw invalidReply();
  if (!Array.isArray(value.choices) || !Array.isArray(value.assignments)) throw invalidReply();
  if (!(value.assignmentId === null || text(value.assignmentId))) throw invalidReply();
  if (!safe(value.revision, 0)) throw invalidReply();
  const context = value.context;
  if (!(context === null || (row(context) && text(context.userId) && text(context.companyId) && text(context.assignmentId) && safe(context.revision, 0)))) throw invalidReply();
  if (value.current !== undefined && !row(value.current)) throw invalidReply();
  const problem = value.problem;
  if (!(problem === undefined || (row(problem) && text(problem.code) && text(problem.message)))) throw invalidReply();
  return value as unknown as AccountWorkContext;
}

/** Work-context read: forwards the validated `from`/`companyId` query and
 * returns the pinned context payload plus the native Set-Cookie verbatim
 * (the router sets it on its response). A missing cookie stays null,
 * exactly like the retained route's inactive-Holding swallow. */
export async function nativeAccountWorkContext(request: Request, input: { from: string; companyId?: string }) {
  const config = settings();
  const target = targetFor(request, 'workContext');
  const query = new URLSearchParams({ from: input.from });
  if (input.companyId !== undefined) query.set('companyId', input.companyId);
  let response: Response;
  try { response = await nativeRequest(new URL(`/api/v1/account/work-context?${query}`, config.base), { method: 'GET', headers: forwardHeaders(request, target) }, config.timeoutMs); }
  catch { throw unavailable(); }
  if (!response.ok) await fail(response);
  let value: unknown;
  try { value = await response.json(); } catch { throw invalidReply(); }
  if (!row(value) || !('data' in value)) throw invalidReply();
  const setCookie = response.headers.get('set-cookie');
  if (setCookie !== null && !text(setCookie, 2048)) throw invalidReply();
  return { data: workContext(value.data), setCookie };
}
