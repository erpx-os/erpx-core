import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';

// Bridge pins for the native Legal portal upload. The former TS session,
// expiry, revocation-timing and recovery-witness cases retired with the
// TS upload/snapshot chain; the native owner cases (stage, bind, receipt
// replay and status-v1 recovery) cover those semantics owner-side. These
// cases pin only the route bridge: exact forwarded wire, response-shape
// validation, error-envelope mapping and fail-closed behavior.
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
const bytes = new TextEncoder().encode('%PDF-bridge-pin');
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
beforeEach(() => {
  native.capture = null; native.reply = null; native.transportFails = false;
  vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG', CONFIG);
  vi.stubEnv('ERPX_PUBLIC_ORIGIN', ORIGIN);
});
afterEach(() => vi.unstubAllEnvs());
function send(makeReply: (key: string) => Response, opts: { origin?: string; omitKey?: boolean; name?: string; body?: Uint8Array } = {}) {
  const key = randomUUID();
  native.reply = makeReply(key);
  const headers: Record<string, string> = { host: 'legal-portal.example.test', origin: opts.origin ?? ORIGIN, cookie: 'session=abc', 'content-type': 'application/pdf', 'x-file-name': opts.name ?? encodeURIComponent('Réply v2.pdf'), 'x-legal-upload-recovery': 'status-v1' };
  if (!opts.omitKey) headers['idempotency-key'] = key;
  const req = new Request(`${ORIGIN}/api/legal-portal/test/${shareId}/upload`, { method: 'POST', headers, body: new Uint8Array(opts.body ?? bytes) });
  return { key, response: POST(req, { params: Promise.resolve({ holdingSlug: 'test', path: [shareId, 'upload'] }) }) };
}

it('forwards the exact upload wire and returns the applied receipt', async () => {
  const { key, response } = send(k => json(200, { data: { id: k } }));
  const res = await response;
  expect(res.status).toBe(200);
  expect(await res.json()).toEqual({ data: { id: key } });
  expect(native.capture?.url).toBe(`http://127.0.0.1:4310/api/legal-portal/test/${shareId}/upload`);
  expect(native.capture?.method).toBe('POST');
  expect(native.capture?.headers).toMatchObject({
    host: 'legal-portal.example.test',
    origin: ORIGIN,
    cookie: 'session=abc',
    'content-type': 'application/pdf',
    'x-file-name': encodeURIComponent('Réply v2.pdf'),
    'idempotency-key': key,
    'x-legal-upload-recovery': 'status-v1',
  });
  expect(Buffer.from(native.capture?.body as Uint8Array).equals(Buffer.from(bytes))).toBe(true);
});

it('returns the status-v1 not-applied recovery outcome unchanged', async () => {
  const fingerprint = 'ab'.repeat(32);
  const { key, response } = send(k => json(200, { data: { uploadOutcome: { id: k, outcome: 'not-applied', requestFingerprint: fingerprint } } }));
  const res = await response;
  expect(res.status).toBe(200);
  expect(await res.json()).toEqual({ data: { uploadOutcome: { id: key, outcome: 'not-applied', requestFingerprint: fingerprint } } });
});

it('preserves the native error envelope status, code and message', async () => {
  const message = 'The legal record changed while the upload was being scanned. Upload it again.';
  const { response } = send(() => json(409, { error: { code: 'LEGAL_VERSION_CONFLICT', message } }));
  const res = await response;
  expect(res.status).toBe(409);
  expect(await res.json()).toEqual({ error: { code: 'LEGAL_VERSION_CONFLICT', message } });
});

it('fails closed on a drifted native reply shape and on transport failure', async () => {
  const drifted = await send(() => json(200, { data: { id: 'different-key' } })).response;
  expect(drifted.status).toBe(503);
  expect(await drifted.json()).toMatchObject({ error: { code: 'NATIVE_LEGAL_PORTAL_RESPONSE_INVALID' } });
  native.transportFails = true;
  const failed = await send(k => json(200, { data: { id: k } })).response;
  expect(failed.status).toBe(503);
  expect(await failed.json()).toMatchObject({ error: { code: 'NATIVE_LEGAL_PORTAL_UNAVAILABLE' } });
});

it('keeps origin and command-key precedence before any native call', async () => {
  const badOrigin = await send(k => json(200, { data: { id: k } }), { origin: 'https://evil.example.test' }).response;
  expect(badOrigin.status).toBe(403);
  expect(await badOrigin.json()).toMatchObject({ error: { code: 'ORIGIN_FORBIDDEN' } });
  expect(native.capture).toBeNull();
  const missingKey = await send(k => json(200, { data: { id: k } }), { omitKey: true }).response;
  expect(missingKey.status).toBe(422);
  expect(await missingKey.json()).toMatchObject({ error: { code: 'COMMAND_KEY_REQUIRED' } });
  expect(native.capture).toBeNull();
});

it('keeps the TS 10 MiB bound and decoded-name failure before any native call', async () => {
  const oversize = new Uint8Array(10 * 1024 * 1024 + 1);
  oversize.set(new TextEncoder().encode('%PDF-'));
  const tooLarge = await send(k => json(200, { data: { id: k } }), { body: oversize }).response;
  expect(tooLarge.status).toBe(413);
  expect(await tooLarge.json()).toMatchObject({ error: { code: 'BODY_TOO_LARGE' } });
  expect(native.capture).toBeNull();
  const malformed = await send(k => json(200, { data: { id: k } }), { name: '%E0%A4%A' }).response;
  expect(malformed.status).toBe(500);
  expect(native.capture).toBeNull();
});

it('fails the upload route closed without native config instead of serving a TS upload', async () => {
  vi.stubEnv('ERPX_NATIVE_LEGAL_PORTAL_CONFIG', '');
  const { response } = send(k => json(200, { data: { id: k } }));
  const res = await response;
  expect(res.status).toBe(503);
  expect(await res.json()).toMatchObject({ error: { code: 'NATIVE_LEGAL_PORTAL_CONFIGURATION_INVALID' } });
  expect(native.capture).toBeNull();
});

it('retires the TS upload-request chain behind the native bridge (deletion pins)', async () => {
  const portal = await import('@erpx/legal-server/adapters/legal/portal');
  expect(portal).not.toHaveProperty('portalUploadRecovery');
  for (const path of [
    '../../../modules/legal/server/src/adapters/portal-upload-request.ts',
    '../../../modules/legal/server/src/public/portal-upload-request.ts',
  ]) expect(existsSync(new URL(path, import.meta.url))).toBe(false);
});
