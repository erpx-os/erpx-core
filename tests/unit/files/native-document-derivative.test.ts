import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('@erpx/platform-runtime-server/public/http', () => ({
  ApiError: class ApiError extends Error {
    constructor(
      readonly status: number,
      readonly code: string,
      message: string,
    ) {
      super(message);
    }
  },
}));

import {
  createNativeDocumentDerivativeClient,
  saveNativeDocumentPage,
  type NativeDocumentDerivativeActor,
  type NativeDocumentDerivativeTransport,
} from '../../../modules/files/server/src/public/native-document-derivative';

const ENV = 'ERPX_NATIVE_FILES_CONFIG';
const CONFIG = {
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: [
    { origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company-1' },
  ],
};
const actor = (overrides: Record<string, unknown> = {}) =>
  ({
    userId: 'user-1',
    assignmentId: 'assignment-1',
    companyId: 'company-1',
    branchId: null,
    departmentId: null,
    holdingId: 'h001',
    holdingSlug: 'acme',
    ...overrides,
  }) as unknown as NativeDocumentDerivativeActor;
const jpeg = () => new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2]).buffer;
const input = () => ({ page: 1, pageCount: 2, originalChecksum: 'a'.repeat(64), bytes: jpeg() });

describe('native document derivative client', () => {
  beforeEach(() => {
    process.env[ENV] = JSON.stringify(CONFIG);
  });
  afterEach(() => {
    delete process.env[ENV];
  });

  it('posts the exact native route, host, origin, key and JPEG body', async () => {
    const seen: { url?: URL; headers?: Record<string, string>; body?: Buffer } = {};
    const transport: NativeDocumentDerivativeTransport = async (url, headers, body) => {
      seen.url = url;
      seen.headers = headers;
      seen.body = body;
      return { status: 200, value: { id: 'derivative-1', page: 1 } };
    };
    const result = await saveNativeDocumentPage(actor(), 'attachment-1', input(), 'key-00000001', { transport });
    expect(result).toEqual({ id: 'derivative-1', page: 1 });
    expect(seen.url?.pathname).toBe('/api/v1/holdings/acme/attachments/attachment-1/derivatives');
    expect(seen.url?.searchParams.get('page')).toBe('1');
    expect(seen.url?.searchParams.get('total')).toBe('2');
    expect(seen.url?.searchParams.get('original')).toBe('a'.repeat(64));
    expect(seen.headers?.host).toBe('acme.jesadakorn.com');
    expect(seen.headers?.origin).toBe('https://acme.jesadakorn.com');
    expect(seen.headers?.['idempotency-key']).toBe('key-00000001');
    expect(seen.headers?.['x-erpx-context-company']).toBe('company-1');
    expect(Buffer.compare(seen.body!, Buffer.from(jpeg()))).toBe(0);
  });

  it('fails closed with 503 when the native config is missing', async () => {
    delete process.env[ENV];
    await expect(
      saveNativeDocumentPage(actor(), 'attachment-1', input(), 'key-00000001'),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_REQUIRED' });
  });

  it('fails closed for an unregistered Holding or company mismatch, with no transport call', async () => {
    const transport = vi.fn<NativeDocumentDerivativeTransport>(async () => ({ status: 200, value: { id: 'x', page: 1 } }));
    await expect(
      saveNativeDocumentPage(actor({ holdingSlug: 'other' }), 'attachment-1', input(), 'key-00000001', { transport }),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_TARGET_UNAVAILABLE' });
    await expect(
      saveNativeDocumentPage(actor({ companyId: 'other-co' }), 'attachment-1', input(), 'key-00000001', { transport }),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_COMPANY_MISMATCH' });
    expect(transport).not.toHaveBeenCalled();
  });

  it('rejects a short key and page-limit or non-JPEG bytes before any transport call', async () => {
    const transport = vi.fn<NativeDocumentDerivativeTransport>(async () => ({ status: 200, value: { id: 'x', page: 1 } }));
    await expect(
      saveNativeDocumentPage(actor(), 'attachment-1', input(), 'short', { transport }),
    ).rejects.toMatchObject({ status: 422, code: 'COMMAND_KEY_REQUIRED' });
    await expect(
      saveNativeDocumentPage(actor(), 'attachment-1', { ...input(), pageCount: 21 }, 'key-00000001', { transport }),
    ).rejects.toMatchObject({ status: 422, code: 'DOCUMENT_PAGE_LIMIT' });
    await expect(
      saveNativeDocumentPage(
        actor(),
        'attachment-1',
        { ...input(), bytes: new Uint8Array([0x25, 0x50]).buffer },
        'key-00000001',
        { transport },
      ),
    ).rejects.toMatchObject({ status: 422, code: 'PAGE_TYPE' });
    expect(transport).not.toHaveBeenCalled();
  });

  it('preserves a bounded native error shape and rejects a malformed success reply', async () => {
    const denied = createNativeDocumentDerivativeClient(CONFIG, async () => ({
      status: 403,
      value: { error: { code: 'DOCUMENT_PREPARATION_FORBIDDEN', message: 'Only the person preparing or reviewing the current stage can prepare document pages.' } },
    }));
    await expect(denied.save(actor(), 'attachment-1', input(), 'key-00000001')).rejects.toMatchObject({
      status: 403,
      code: 'DOCUMENT_PREPARATION_FORBIDDEN',
    });
    const wrongPage = createNativeDocumentDerivativeClient(CONFIG, async () => ({
      status: 200,
      value: { id: 'derivative-1', page: 2 },
    }));
    await expect(wrongPage.save(actor(), 'attachment-1', input(), 'key-00000001')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_DOCUMENT_DERIVATIVE_RESPONSE_INVALID',
    });
  });

  it('maps a transport failure to a fail-closed 503', async () => {
    const client = createNativeDocumentDerivativeClient(CONFIG, async () => {
      throw new Error('connect refused');
    });
    await expect(client.save(actor(), 'attachment-1', input(), 'key-00000001')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_DOCUMENT_DERIVATIVE_UNAVAILABLE',
    });
  });
});
