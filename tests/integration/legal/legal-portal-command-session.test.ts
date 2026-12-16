import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { randomUUID } from 'node:crypto';

// Bridge pins for the native Legal portal command. The former TS
// portal-command-request session/revocation chain retired behind this
// bridge; the native owner cases (legal-application portalCommand parity:
// accept/comment/view/billing.submit, sign/decline refusal, receipt
// replay) cover those semantics owner-side. These cases pin only the
// route bridge: exact forwarded wire, response-shape validation,
// error-envelope mapping and fail-closed behavior.
const native = vi.hoisted(() => ({
  capture: null as null | { url: string; method?: string; headers: Record<string, string>; body?: string | Uint8Array },
  reply: null as null | Response,
  transportFails: false,
}));
vi.mock("@erpx/platform-runtime-server/public/native-http", () => ({
  nativeRequest: async (url: URL, init: { method?: string; headers: Record<string, string>; body?: string | Uint8Array }) => {
    native.capture = { url: url.href, method: init.method, headers: init.headers, body: init.body };
    if (native.transportFails) throw Error('loopback down');
    return native.reply!;
  },
}));
import { POST } from '@erpx/product-legal-portal-ui/routes/api/legal-portal/[holdingSlug]/[[...path]]/route';
const ORIGIN = 'https://legal-portal.example.test';
const CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:4310', timeoutMs: 5000, holdings: [{ origin: ORIGIN, holdingSlug: 'test', holdingId: 'h001' }] });
const shareId = 'share-1';
const command = { action: 'comment', shareId, body: 'Bridge-pinned comment' };
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
beforeEach(() => {
  native.capture = null; native.reply = null; native.transportFails = false;
  vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG', CONFIG);
  vi.stubEnv('ERPX_PUBLIC_ORIGIN', ORIGIN);
});
afterEach(() => vi.unstubAllEnvs());
function send(makeReply: (key: string) => Response, opts: { origin?: string; omitKey?: boolean; body?: unknown } = {}) {
  const key = randomUUID();
  native.reply = makeReply(key);
  const headers: Record<string, string> = { host: 'legal-portal.example.test', origin: opts.origin ?? ORIGIN, cookie: 'session=abc', 'content-type': 'application/json' };
  if (!opts.omitKey) headers['idempotency-key'] = key;
  const req = new Request(`${ORIGIN}/api/legal-portal/test`, { method: 'POST', headers, body: JSON.stringify(opts.body ?? command) });
  return { key, response: POST(req, { params: Promise.resolve({ holdingSlug: 'test', path: [] }) }) };
}

it('forwards the exact command wire and returns the applied receipt', async () => {
  const { key, response } = send(() => json(200, { data: { id: shareId } }));
  const res = await response;
  expect(res.status).toBe(200);
  expect(await res.json()).toEqual({ data: { id: shareId } });
  expect(native.capture?.url).toBe(`http://127.0.0.1:4310/api/legal-portal/test`);
  expect(native.capture?.method).toBe('POST');
  expect(native.capture?.headers).toMatchObject({
    host: 'legal-portal.example.test',
    origin: ORIGIN,
    cookie: 'session=abc',
    'content-type': 'application/json',
    'idempotency-key': key,
  });
  expect(JSON.parse(native.capture?.body as string)).toEqual(command);
});

it('preserves the native error envelope status, code and message', async () => {
  const message = 'This command key belongs to another request.';
  const { response } = send(() => json(409, { error: { code: 'IDEMPOTENCY_CONFLICT', message } }));
  const res = await response;
  expect(res.status).toBe(409);
  expect(await res.json()).toEqual({ error: { code: 'IDEMPOTENCY_CONFLICT', message } });
});

it('fails closed on a drifted native reply shape and on transport failure', async () => {
  const drifted = await send(() => json(200, { data: { id: shareId, extra: true } })).response;
  expect(drifted.status).toBe(503);
  expect(await drifted.json()).toMatchObject({ error: { code: 'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID' } });
  native.transportFails = true;
  const failed = await send(() => json(200, { data: { id: shareId } })).response;
  expect(failed.status).toBe(503);
  expect(await failed.json()).toMatchObject({ error: { code: 'NATIVE_LEGAL_PORTAL_UNAVAILABLE' } });
});

it('keeps origin and command-key precedence before any native call', async () => {
  const badOrigin = await send(() => json(200, { data: { id: shareId } }), { origin: 'https://evil.example.test' }).response;
  expect(badOrigin.status).toBe(403);
  expect(await badOrigin.json()).toMatchObject({ error: { code: 'ORIGIN_FORBIDDEN' } });
  expect(native.capture).toBeNull();
  const missingKey = await send(() => json(200, { data: { id: shareId } }), { omitKey: true }).response;
  expect(missingKey.status).toBe(422);
  expect(await missingKey.json()).toMatchObject({ error: { code: 'COMMAND_KEY_REQUIRED' } });
  expect(native.capture).toBeNull();
});

it('fails the command route closed without native config instead of serving a TS command', async () => {
  vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG', '');
  const { response } = send(() => json(200, { data: { id: shareId } }));
  const res = await response;
  expect(res.status).toBe(503);
  expect(await res.json()).toMatchObject({ error: { code: 'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID' } });
  expect(native.capture).toBeNull();
});
