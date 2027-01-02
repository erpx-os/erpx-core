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
  parseNativeDocumentDerivativeConfig,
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
const browserRows = () => {
  const pair = {
    systemUserId: 'system:attachment-reconciliation',
    systemAssignmentId: 'system:attachment-reconciliation',
  };
  const seed = [
    { holdingId: 'h001', holdingSlug: 'simulation', host: 'simulation.erpxbrowser.test', companyId: 'acme-co' },
    { holdingId: 'h002', holdingSlug: 'riverside-lantern', host: 'riverside.erpxbrowser.test', companyId: 'riverside-co' },
    { holdingId: 'h003', holdingSlug: 'erpx', host: 'erpx.erpxbrowser.test', companyId: 'erpx-co' },
  ].map(row => ({ ...row, origin: `https://${row.host}`, ...pair }));
  const lead = seed[0]!;
  const expense = Array.from({ length: 32 }, (_, index) => ({ ...lead, companyId: `expense-co-${index + 1}` }));
  return [...seed, ...expense, { ...seed[2]!, companyId: 'browser-erpx-realm' }];
};
const browserConfig = () => ({
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: browserRows(),
});
const expectConfigInvalid = (value: unknown) => {
  try {
    parseNativeDocumentDerivativeConfig(value);
  } catch (error) {
    expect(error).toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_CONFIGURATION_INVALID' });
    return;
  }
  throw new Error('expected configuration to fail closed');
};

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

  it('accepts the 36-row browser multi-company enrollment and saves for the exact actor company', async () => {
    const multi = browserConfig();
    expect(parseNativeDocumentDerivativeConfig(multi).holdings).toHaveLength(36);
    process.env[ENV] = JSON.stringify(multi);
    const seen: { url?: URL; headers?: Record<string, string> } = {};
    const transport: NativeDocumentDerivativeTransport = async (url, headers) => {
      seen.url = url;
      seen.headers = headers;
      return { status: 200, value: { id: 'derivative-1', page: 1 } };
    };
    const result = await saveNativeDocumentPage(
      actor({ holdingId: 'h001', holdingSlug: 'simulation', companyId: 'expense-co-32' }),
      'attachment-1',
      input(),
      'key-00000001',
      { transport },
    );
    expect(result).toEqual({ id: 'derivative-1', page: 1 });
    expect(seen.url?.pathname).toBe('/api/v1/holdings/simulation/attachments/attachment-1/derivatives');
    expect(seen.headers?.host).toBe('simulation.erpxbrowser.test');
    expect(seen.headers?.origin).toBe('https://simulation.erpxbrowser.test');
    expect(seen.headers?.['x-erpx-context-company']).toBe('expense-co-32');

    await saveNativeDocumentPage(
      actor({ holdingId: 'h003', holdingSlug: 'erpx', companyId: 'browser-erpx-realm' }),
      'attachment-1',
      input(),
      'key-00000001',
      { transport },
    );
    expect(seen.url?.pathname).toBe('/api/v1/holdings/erpx/attachments/attachment-1/derivatives');
    expect(seen.headers?.host).toBe('erpx.erpxbrowser.test');
    expect(seen.headers?.['x-erpx-context-company']).toBe('browser-erpx-realm');
  });

  it('denies unenrolled companies and unknown Holdings in the multi-company enrollment without transport', async () => {
    process.env[ENV] = JSON.stringify(browserConfig());
    const transport = vi.fn<NativeDocumentDerivativeTransport>(async () => ({ status: 200, value: { id: 'x', page: 1 } }));
    await expect(
      saveNativeDocumentPage(
        actor({ holdingId: 'h001', holdingSlug: 'simulation', companyId: 'riverside-co' }),
        'attachment-1',
        input(),
        'key-00000001',
        { transport },
      ),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_COMPANY_MISMATCH' });
    await expect(
      saveNativeDocumentPage(
        actor({ holdingId: 'h002', holdingSlug: 'riverside-lantern', companyId: 'acme-co' }),
        'attachment-1',
        input(),
        'key-00000001',
        { transport },
      ),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_COMPANY_MISMATCH' });
    await expect(
      saveNativeDocumentPage(
        actor({ holdingId: 'h009', holdingSlug: 'unknown', companyId: 'acme-co' }),
        'attachment-1',
        input(),
        'key-00000001',
        { transport },
      ),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_TARGET_UNAVAILABLE' });
    expect(transport).not.toHaveBeenCalled();
  });

  it('rejects duplicate pairs and conflicting origin, slug, host or system pairs in the enrollment', () => {
    const duplicate = browserConfig();
    duplicate.holdings.push({ ...duplicate.holdings[0]! });
    expectConfigInvalid(duplicate);

    const conflictingOrigin = browserConfig();
    conflictingOrigin.holdings[3] = {
      ...conflictingOrigin.holdings[3]!,
      origin: 'https://other.erpxbrowser.test',
      host: 'other.erpxbrowser.test',
    };
    expectConfigInvalid(conflictingOrigin);

    const conflictingSlug = browserConfig();
    conflictingSlug.holdings[3] = { ...conflictingSlug.holdings[3]!, holdingSlug: 'other' };
    expectConfigInvalid(conflictingSlug);

    const conflictingHost = browserConfig();
    conflictingHost.holdings[3] = { ...conflictingHost.holdings[3]!, host: 'other.erpxbrowser.test' };
    expectConfigInvalid(conflictingHost);

    const conflictingPair = browserConfig();
    conflictingPair.holdings[3] = {
      ...conflictingPair.holdings[3]!,
      systemUserId: 'other-system-user',
      systemAssignmentId: 'other-system-assignment',
    };
    expectConfigInvalid(conflictingPair);

    const partialPair = browserConfig();
    const partialRow: Record<string, unknown> = { ...partialPair.holdings[0]! };
    delete partialRow.systemAssignmentId;
    partialPair.holdings[0] = partialRow as (typeof partialPair.holdings)[number];
    expectConfigInvalid(partialPair);

    const missingPairOnSibling = browserConfig();
    const siblingRow: Record<string, unknown> = { ...missingPairOnSibling.holdings[3]! };
    delete siblingRow.systemUserId;
    delete siblingRow.systemAssignmentId;
    missingPairOnSibling.holdings[3] = siblingRow as (typeof missingPairOnSibling.holdings)[number];
    expectConfigInvalid(missingPairOnSibling);

    const missingCompany = browserConfig();
    const companyRow: Record<string, unknown> = { ...missingCompany.holdings[0]! };
    delete companyRow.companyId;
    missingCompany.holdings[0] = companyRow as (typeof missingCompany.holdings)[number];
    expectConfigInvalid(missingCompany);

    const originOwnedElsewhere = browserConfig();
    originOwnedElsewhere.holdings.push({
      ...originOwnedElsewhere.holdings[0]!,
      holdingId: 'h009',
      companyId: 'acme-co',
    });
    expectConfigInvalid(originOwnedElsewhere);
  });

  it('fails closed when the Holding selectors disagree in the multi-company enrollment, with no transport call', async () => {
    process.env[ENV] = JSON.stringify(browserConfig());
    const transport = vi.fn<NativeDocumentDerivativeTransport>(async () => ({ status: 200, value: { id: 'x', page: 1 } }));
    for (const selected of [
      actor({ holdingId: 'h001', holdingSlug: 'riverside-lantern', companyId: 'acme-co' }),
      actor({ holdingId: 'h002', holdingSlug: 'simulation', companyId: 'riverside-co' }),
    ]) {
      await expect(
        saveNativeDocumentPage(selected, 'attachment-1', input(), 'key-00000001', { transport }),
      ).rejects.toMatchObject({ status: 503, code: 'NATIVE_DOCUMENT_DERIVATIVE_TARGET_UNAVAILABLE' });
    }
    expect(transport).not.toHaveBeenCalled();
  });

  it('preserves the 1..64 cap in the multi-company enrollment', () => {
    const full = browserConfig();
    full.holdings.push(
      ...Array.from({ length: 28 }, (_, index) => ({ ...full.holdings[0]!, companyId: `expense-co-${33 + index}` })),
    );
    expect(parseNativeDocumentDerivativeConfig(full).holdings).toHaveLength(64);

    const capped = browserConfig();
    capped.holdings.push(
      ...Array.from({ length: 29 }, (_, index) => ({ ...capped.holdings[0]!, companyId: `expense-co-${33 + index}` })),
    );
    expectConfigInvalid(capped);
  });
});

describe('native document derivative missing-host derivation', () => {
  const omitHost = (row: Record<string, unknown>) => {
    const copy = { ...row };
    delete copy.host;
    return copy;
  };
  const single = (row: Record<string, unknown>) => ({
    privateBaseUrl: 'http://127.0.0.1:3198',
    timeoutMs: 10000,
    holdings: [row],
  });

  it('derives a missing host and accepts an explicit equal host', async () => {
    const seen: { headers?: Record<string, string> } = {};
    const transport: NativeDocumentDerivativeTransport = async (_url, headers) => {
      seen.headers = headers;
      return { status: 200, value: { id: 'derivative-1', page: 1 } };
    };
    process.env[ENV] = JSON.stringify(single(omitHost({ ...CONFIG.holdings[0], host: 'acme.jesadakorn.com' })));
    await saveNativeDocumentPage(actor(), 'attachment-1', input(), 'key-00000001', { transport });
    expect(seen.headers?.host).toBe('acme.jesadakorn.com');
    expect(seen.headers?.origin).toBe('https://acme.jesadakorn.com');

    process.env[ENV] = JSON.stringify(single({ ...CONFIG.holdings[0], host: 'acme.jesadakorn.com' }));
    await saveNativeDocumentPage(actor(), 'attachment-1', input(), 'key-00000001', { transport });
    expect(seen.headers?.host).toBe('acme.jesadakorn.com');

    const derived = browserConfig();
    derived.holdings = derived.holdings.map(row => omitHost(row)) as unknown as typeof derived.holdings;
    expect(parseNativeDocumentDerivativeConfig(derived).holdings).toHaveLength(36);
    process.env[ENV] = JSON.stringify(derived);
    await saveNativeDocumentPage(
      actor({ holdingId: 'h001', holdingSlug: 'simulation', companyId: 'expense-co-32' }),
      'attachment-1',
      input(),
      'key-00000001',
      { transport },
    );
    expect(seen.headers?.host).toBe('simulation.erpxbrowser.test');
    expect(seen.headers?.['x-erpx-context-company']).toBe('expense-co-32');
  });

  it('rejects any present host that is null, blank, malformed or mismatched', () => {
    for (const host of [
      null,
      '',
      '   ',
      'other.jesadakorn.com',
      'acme.jesadakorn.com:8443',
      'acme.jesadakorn.com:443',
      'ACME.JESADAKORN.COM',
      'acme_jesadakorn.com',
      'acme.jesadakorn.com.',
      123,
    ]) {
      const row: Record<string, unknown> = { ...CONFIG.holdings[0] };
      row.host = host;
      expectConfigInvalid(single(row));
    }
  });

  it('derives only from a canonical https origin and rejects every other origin shape', () => {
    for (const origin of [
      null,
      '',
      'not-a-url',
      'http://acme.jesadakorn.com',
      'https://acme.jesadakorn.com/',
      'https://acme.jesadakorn.com/path',
      'https://acme.jesadakorn.com?x=1',
      'https://acme.jesadakorn.com#frag',
      'https://user@acme.jesadakorn.com',
      'https://user:pass@acme.jesadakorn.com',
      'https://acme.jesadakorn.com:8443',
      'https://acme.jesadakorn.com:443',
      'https://ACME.JESADAKORN.COM',
      'https://exa_mple.jesadakorn.com',
      'https://acme.jesadakorn.com.',
      'https://-acme.jesadakorn.com',
    ]) {
      const row: Record<string, unknown> = { ...CONFIG.holdings[0] };
      row.origin = origin;
      expectConfigInvalid(single(row));
    }
  });
});
