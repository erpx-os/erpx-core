import { describe, it, expect, vi, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));

import {
  createNativeAttachmentCommandClient,
  createNativePortalAttachmentCommandClient,
  createNativeAttachmentReadClient,
  nativeAttachmentCommandConfiguration,
  nativeAttachmentCommandFailure,
  nativeAttachmentReadAvailable,
  nativeAttachmentReadConfiguration,
  nativeAttachmentReadFailure,
  NativeAttachmentReadError,
  NativeGenericLinkContentError,
  NativeSupplierBillLinkContentError,
} from '../../../modules/files/server/src/public/native-attachments';
import type { NativeAttachmentPageContext } from '../../../modules/files/server/src/public/native-attachments';

const config = (overrides: Record<string, unknown> = {}) =>
  JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993',
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    ...overrides,
  });
const parsed = (overrides: Record<string, unknown> = {}) =>
  nativeAttachmentReadConfiguration(config(overrides));
const incoming = (overrides: Record<string, string> = {}) =>
  new Headers({
    host: 'acme.example.com',
    cookie: '__Host-erpx-product=session',
    ...overrides,
  });
const actor: NativeAttachmentPageContext = {
  userId: 'actor',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'assignment-actor',
  role: 'owner',
  assignmentScope: 'holding',
  scope: { kind: 'holding' },
  authority: { revision: 7, assignmentVersion: 3 },
  modules: ['records'],
  iam: { permissions: ['records.read'] },
};
const context = {
  userId: 'actor',
  holdingId: 'h001',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  branchSlug: null,
  departmentSlug: null,
  assignmentId: 'assignment-actor',
  assignmentVersion: 3,
  revision: 7,
  role: 'owner',
  scopeKind: 'holding',
  modules: ['records'],
  permissions: ['records.read'],
  expiresAt: 9_007_199_254_740_991,
};
const linkRow = {
  id: 'link-1',
  sourceId: 'source-1',
  filename: 'evidence.pdf',
  mediaType: 'application/pdf',
  bytes: 12,
  sourceState: 'available',
  linkState: 'draft',
  caption: null,
  previewAvailable: true,
  createdAt: 1_000,
  expiresAt: 11_000,
  boundAt: null,
};
const setRow = {
  id: 'set-1',
  targetType: 'asset',
  targetId: 'asset-1',
  componentKind: 'record',
  componentRef: null,
  purposeKey: 'manual',
  expectedTargetVersion: 3,
  policyVersion: 1,
  classification: 'internal',
  requiredCount: 1,
  maxFiles: 10,
  state: 'draft',
  createdAt: 1_000,
  updatedAt: 1_100,
  links: [linkRow],
};
const statusRow = {
  linkId: 'link-1',
  setId: 'set-1',
  sourceId: 'source-1',
  sourceState: 'available',
  linkState: 'draft',
  scan: {
    attempts: 1,
    lastResult: 'clean',
    lastError: null,
    signature: 'Signature',
    definitionUpdatedAt: 1_000,
    scannedAt: 1_000,
  },
  previewAvailable: true,
  bindable: true,
  expiresAt: 11_000,
  boundAt: null,
  withdrawnAt: null,
};
const throwsCode = (action: () => unknown, code: string) => {
  try {
    action();
  } catch (error) {
    expect(error).toMatchObject({ code });
    return;
  }
  throw new Error(`Expected ${code}`);
};
const ok = (value: unknown) =>
  new Response(JSON.stringify(value), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
const input = {
  holdingSlug: 'acme',
  targetType: 'asset',
  targetId: 'asset-1',
  purposeKey: 'manual',
  componentKind: 'record',
  expectedTargetVersion: 3,
  readOnly: false,
};

afterEach(() => {
  delete process.env.ERPX_NATIVE_ATTACHMENT_READ_CONFIG;
  delete process.env.ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG;
  vi.unstubAllEnvs();
});

describe('native Files attachment metadata transport', () => {
  it('forwards the exact set query, selected context and private headers', async () => {
    const transport = vi.fn().mockResolvedValue(ok({ data: [setRow], context }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const rows = await client.list(incoming(), actor, { ...input, readOnly: true });
    expect(rows).toEqual([setRow]);
    const [method, url, headers, body] = transport.mock.calls[0]!;
    expect(method).toBe('GET');
    expect(url.toString()).toBe(
      'http://127.0.0.1:44993/api/v1/holdings/acme/attachment-sets?targetType=asset&targetId=asset-1&purposeKey=manual&componentKind=record&expectedTargetVersion=3&readOnly=true',
    );
    expect(headers.get('host')).toBe('acme.example.com');
    expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
    expect(headers.get('x-erpx-context-company')).toBe('company');
    expect(headers.get('x-erpx-context-assignment')).toBe('assignment-actor');
    expect(headers.get('x-erpx-context-revision')).toBe('7');
    expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
    expect(headers.get('x-erpx-workspace-branch')).toBeNull();
    expect(headers.get('idempotency-key')).toBeNull();
    expect(headers.get('origin')).toBeNull();
    expect(body).toBeUndefined();
  });

  it('forwards the exact status path and complete scan evidence', async () => {
    const transport = vi.fn().mockResolvedValue(ok({ data: statusRow, context }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const status = await client.status(incoming(), actor, 'acme', 'link-1');
    expect(status).toEqual(statusRow);
    const [method, url] = transport.mock.calls[0]!;
    expect(method).toBe('GET');
    expect(url.toString()).toBe(
      'http://127.0.0.1:44993/api/v1/holdings/acme/attachment-links/link-1/status',
    );
  });

  it('rejects unknown query, wrong link identity and cross-Company response shapes', async () => {
    const transport = vi.fn().mockResolvedValue(ok({ data: [setRow], context }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    await expect(
      client.list(incoming(), actor, { ...input, componentKind: 'document' }),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_READ_REQUEST_INVALID' });
    await expect(client.status(incoming(), actor, 'acme', 'link/other')).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_REQUEST_INVALID',
    });
    const wrongStatus = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(ok({ data: { ...statusRow, linkId: 'link-other' }, context })),
    );
    await expect(wrongStatus.status(incoming(), actor, 'acme', 'link-1')).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_RESPONSE_INVALID',
    });
  });

  it('rejects malformed, oversized, non-JSON and context-changed responses', async () => {
    const extra = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(ok({ data: [{ ...setRow, unexpected: true }], context })),
    );
    await expect(extra.list(incoming(), actor, input)).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_RESPONSE_INVALID',
    });

    const reordered = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(
        ok({
          data: [
            {
              ...setRow,
              links: [
                { ...linkRow, id: 'link-2', createdAt: 2_000 },
                { ...linkRow, id: 'link-1', createdAt: 1_000 },
              ],
            },
          ],
          context,
        }),
      ),
    );
    await expect(reordered.list(incoming(), actor, input)).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_RESPONSE_INVALID',
    });

    const changedContext = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(ok({ data: [setRow], context: { ...context, companyId: 'other' } })),
    );
    await expect(changedContext.list(incoming(), actor, input)).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_CONTEXT_CHANGED',
    });

    const html = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(
        new Response('<html></html>', { status: 200, headers: { 'content-type': 'text/html' } }),
      ),
    );
    await expect(html.list(incoming(), actor, input)).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_RESPONSE_INVALID',
    });

    const oversized = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(
        new Response('x'.repeat(2 * 1024 * 1024 + 1), {
          status: 200,
          headers: { 'content-type': 'application/json' },
        }),
      ),
    );
    await expect(oversized.list(incoming(), actor, input)).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_RESPONSE_LIMIT',
    });
  });

  it('preserves bounded owner error codes and never falls back after a configured failure', async () => {
    const denied = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockResolvedValue(
        new Response(
          JSON.stringify({
            error: { code: 'ATTACHMENT_LINK_NOT_FOUND', message: 'File link not found.' },
          }),
          { status: 404, headers: { 'content-type': 'application/json' } },
        ),
      ),
    );
    await expect(denied.status(incoming(), actor, 'acme', 'link-1')).rejects.toMatchObject({
      code: 'ATTACHMENT_LINK_NOT_FOUND',
      status: 404,
    });
    expect(nativeAttachmentReadFailure(new NativeAttachmentReadError('ATTACHMENT_LINK_NOT_FOUND', 404))).toEqual({
      status: 404,
      code: 'ATTACHMENT_LINK_NOT_FOUND',
      message: 'The native file reader could not complete the request.',
    });

    const offline = createNativeAttachmentReadClient(
      parsed(),
      vi.fn().mockRejectedValue(new Error('connect ECONNREFUSED')),
    );
    await expect(offline.list(incoming(), actor, input)).rejects.toMatchObject({
      code: 'NATIVE_ATTACHMENT_READ_UNAVAILABLE',
    });

    const unknownHost = createNativeAttachmentReadClient(parsed(), vi.fn());
    await expect(
      unknownHost.list(incoming({ host: 'other.example.com' }), actor, input),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_READ_AUTHORITY_INVALID' });
  });

  it('validates the private configuration and fails closed on unsafe targets', () => {
    expect(nativeAttachmentReadAvailable()).toBe(false);
    vi.stubEnv('ERPX_NATIVE_ATTACHMENT_READ_CONFIG', config());
    expect(nativeAttachmentReadAvailable()).toBe(true);
    for (const privateBaseUrl of [
      'http://localhost:44993',
      'https://127.0.0.1:44993',
      'http://127.0.0.1:3100',
      'http://127.0.0.1:3200',
      'http://127.0.0.1:5432',
      'http://127.0.0.1:44993/path',
      'http://user:pass@127.0.0.1:44993',
    ]) {
      throwsCode(() => createNativeAttachmentReadClient(parsed({ privateBaseUrl }), vi.fn()), 'NATIVE_ATTACHMENT_READ_CONFIGURATION_INVALID');
    }
    for (const holdings of [
      [{ origin: 'http://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
      [{ origin: 'https://acme.example.com:8443', holdingSlug: 'acme', holdingId: 'h001' }],
      [{ origin: 'https://acme.example.com/path', holdingSlug: 'acme', holdingId: 'h001' }],
      [{ origin: 'https://acme.example.com', holdingSlug: 'Acme', holdingId: 'h001' }],
      [
        { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' },
        { origin: 'https://acme.example.com', holdingSlug: 'other', holdingId: 'h002' },
      ],
    ]) {
      throwsCode(() => createNativeAttachmentReadClient(parsed({ holdings }), vi.fn()), 'NATIVE_ATTACHMENT_READ_CONFIGURATION_INVALID');
    }
    throwsCode(
      () => nativeAttachmentReadConfiguration('{'),
      'NATIVE_ATTACHMENT_READ_CONFIGURATION_INVALID',
    );
  });
});

describe('native Files attachment command transport', () => {
  const withdrawnRow = {
    ...statusRow,
    linkState: 'withdrawn',
    bindable: false,
    withdrawnAt: 5_000,
  };
  const commandIncoming = () =>
    new Headers({
      host: 'acme.example.com',
      origin: 'https://acme.example.com',
      cookie: '__Host-erpx-product=session',
    });

  it('preserves the exact payment-owner refusal returned by shared bind', async () => {
    const error = { code: 'NATIVE_SERVICE_PAYMENT_REQUIRED', message: 'Bind this evidence through the current payment confirmation.' };
    const client = createNativeAttachmentCommandClient(parsed(), async () => Response.json({ error }, { status: 503 }));
    const rejected = await client.bindShared(commandIncoming(), actor, 'acme', 'set-1', {
      expectedTargetVersion: 3, key: 'shared-bind-key',
    }).catch((failure: unknown) => failure);
    expect(nativeAttachmentCommandFailure(rejected)).toEqual({ status: 503, ...error });
  });

  it('passes long UTF-8 set IDs to the shared owner selector', async () => {
    const transport = vi.fn(async () => ok({
      data: { kind: 'retained', route: 'field', compatibilityAdapter: false }, context,
    }));
    const client = createNativeAttachmentCommandClient(parsed(), transport);
    const setId = `set-${'ช'.repeat(220)}`;
    const command = { expectedTargetVersion: 3, key: 'shared-bind-key' };
    await expect(client.bindShared(commandIncoming(), actor, 'acme', setId, command))
      .resolves.toEqual({ kind: 'retained', route: 'field', compatibilityAdapter: false });
    expect(transport).toHaveBeenCalledWith(
      expect.objectContaining({ pathname: `/api/v1/holdings/acme/attachment-sets/${encodeURIComponent(setId)}/shared-bind` }),
      expect.any(Headers), expect.any(String), expect.any(AbortSignal),
    );
    await expect(client.bindShared(commandIncoming(), actor, 'acme', 'set-\0invalid', command))
      .rejects.toMatchObject({ status: 422 });
    expect(transport).toHaveBeenCalledOnce();
  });

  it('forwards shared bind, preserves the configured origin and decodes only typed decisions', async () => {
    const retained = { kind: 'retained', route: 'generic', compatibilityAdapter: true };
    const result = {
      setId: 'set-1',
      version: 3,
      manifest: [{
        linkId: 'link-1', sourceId: 'source-1', purposeKey: 'logo',
        checksumSha256: 'a'.repeat(64), mediaType: 'image/png', bytes: 10,
      }],
    };
    const applied = { kind: 'applied', result };
    const transport = vi.fn()
      .mockResolvedValueOnce(ok({ data: retained, context }))
      .mockResolvedValueOnce(ok({ data: applied, context }))
      .mockResolvedValueOnce(ok({ data: { ...retained, route: 'unknown' }, context }));
    const client = createNativeAttachmentCommandClient(parsed(), transport);
    const headers = commandIncoming();
    headers.delete('origin');
    const command = { expectedTargetVersion: 3, key: 'shared-bind-key' };
    expect(await client.bindShared(headers, actor, 'acme', 'set-1', command)).toEqual(retained);
    expect(await client.bindShared(headers, actor, 'acme', 'set-1', command)).toEqual(applied);
    await expect(client.bindShared(headers, actor, 'acme', 'set-1', command))
      .rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_COMMAND_RESPONSE_INVALID' });

    const [url, sent, body] = transport.mock.calls[0]!;
    expect(url.pathname).toBe('/api/v1/holdings/acme/attachment-sets/set-1/shared-bind');
    expect(sent.get('origin')).toBe('https://acme.example.com');
    expect(sent.get('idempotency-key')).toBe('shared-bind-key');
    expect(sent.get('x-erpx-context-company')).toBe('company');
    expect(sent.get('cookie')).toBe('__Host-erpx-product=session');
    expect(JSON.parse(body)).toEqual({ expectedTargetVersion: 3 });
  });

  it('forwards the exact reason, key, origin and selected context', async () => {
    const transport = vi.fn().mockResolvedValue(ok({ data: withdrawnRow, context }));
    const client = createNativeAttachmentCommandClient(parsed(), transport);
    const row = await client.withdraw(
      commandIncoming(),
      actor,
      'acme',
      'link-1',
      { reason: '  duplicate upload  ', key: 'withdraw-key-1' },
    );
    expect(row).toEqual(withdrawnRow);
    const [url, headers, body] = transport.mock.calls[0]!;
    expect(url.toString()).toBe(
      'http://127.0.0.1:44993/api/v1/holdings/acme/attachment-links/link-1/withdraw',
    );
    expect(headers.get('host')).toBe('acme.example.com');
    expect(headers.get('origin')).toBe('https://acme.example.com');
    expect(headers.get('content-type')).toBe('application/json');
    expect(headers.get('idempotency-key')).toBe('withdraw-key-1');
    expect(headers.get('x-erpx-context-company')).toBe('company');
    expect(headers.get('x-erpx-context-assignment')).toBe('assignment-actor');
    expect(headers.get('x-erpx-context-revision')).toBe('7');
    expect(headers.get('x-erpx-context-assignment-version')).toBe('3');
    expect(JSON.parse(body)).toEqual({ reason: 'duplicate upload' });
  });

  it('rejects a non-withdrawn reply, a changed context and a missing origin', async () => {
    const draft = createNativeAttachmentCommandClient(
      parsed(),
      vi.fn().mockResolvedValue(ok({ data: statusRow, context })),
    );
    await expect(
      draft.withdraw(commandIncoming(), actor, 'acme', 'link-1', {
        reason: 'duplicate upload',
        key: 'withdraw-key-1',
      }),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_COMMAND_RESPONSE_INVALID' });

    const changed = createNativeAttachmentCommandClient(
      parsed(),
      vi.fn().mockResolvedValue(ok({
        data: withdrawnRow,
        context: { ...context, assignmentVersion: 4 },
      })),
    );
    await expect(
      changed.withdraw(commandIncoming(), actor, 'acme', 'link-1', {
        reason: 'duplicate upload',
        key: 'withdraw-key-1',
      }),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_READ_CONTEXT_CHANGED' });

    const noOrigin = createNativeAttachmentCommandClient(parsed(), vi.fn());
    await expect(
      noOrigin.withdraw(
        new Headers({ host: 'acme.example.com', cookie: '__Host-erpx-product=session' }),
        actor,
        'acme',
        'link-1',
        { reason: 'duplicate upload', key: 'withdraw-key-1' },
      ),
    ).rejects.toMatchObject({ code: 'ORIGIN_FORBIDDEN', status: 403 });
  });

  it('maps configured writes to a bounded unavailable error and fails closed', async () => {
    expect(
      readFileSync(
        new URL('../../../modules/files/server/src/public/native-attachments.ts', import.meta.url),
        'utf8',
      ),
    ).not.toContain('nativeAttachmentCommandAvailable');
    throwsCode(
      () => nativeAttachmentCommandConfiguration('{'),
      'NATIVE_ATTACHMENT_COMMAND_CONFIGURATION_INVALID',
    );
    throwsCode(
      () =>
        nativeAttachmentCommandConfiguration(
          JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44993', timeoutMs: 1000, holdings: [] }),
        ),
      'NATIVE_ATTACHMENT_COMMAND_CONFIGURATION_INVALID',
    );
    const offline = createNativeAttachmentCommandClient(
      parsed(),
      vi.fn().mockRejectedValue(new Error('connect ECONNREFUSED')),
    );
    await expect(
      offline.withdraw(commandIncoming(), actor, 'acme', 'link-1', {
        reason: 'duplicate upload',
        key: 'withdraw-key-1',
      }),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_COMMAND_UNAVAILABLE', status: 503 });
    expect(
      nativeAttachmentCommandFailure(
        new NativeAttachmentReadError('NATIVE_ATTACHMENT_COMMAND_UNAVAILABLE', 503),
      ),
    ).toEqual({
      status: 503,
      code: 'NATIVE_ATTACHMENT_WRITER_UNAVAILABLE',
      message: 'The native file writer is unavailable.',
    });
  });
});


describe('native Customer portal Files command transport', () => {
  const withdrawnRow = {
    ...statusRow,
    linkState: 'withdrawn',
    bindable: false,
    withdrawnAt: 5_000,
  };
  const portalIncoming = () =>
    new Headers({
      host: 'acme.example.com',
      origin: 'https://acme.example.com',
      cookie: '__Host-erpx-product=portal-session',
    });

  it('forwards only the portal cookie, origin, key and bounded reason', async () => {
    const transport = vi.fn().mockResolvedValue(ok({ data: withdrawnRow }));
    const client = createNativePortalAttachmentCommandClient(parsed(), transport);
    const row = await client.withdraw(portalIncoming(), 'acme', 'link-1', {
      reason: '  duplicate upload  ',
      key: 'withdraw-key-1',
    });
    expect(row).toEqual(withdrawnRow);
    const [url, headers, body] = transport.mock.calls[0]!;
    expect(url.toString()).toBe(
      'http://127.0.0.1:44993/api/customer-portal/acme/attachments/attachment-links/link-1/withdraw',
    );
    expect(headers.get('host')).toBe('acme.example.com');
    expect(headers.get('origin')).toBe('https://acme.example.com');
    expect(headers.get('idempotency-key')).toBe('withdraw-key-1');
    expect(headers.get('cookie')).toBe('__Host-erpx-product=portal-session');
    expect(headers.get('x-erpx-context-company')).toBeNull();
    expect(JSON.parse(body)).toEqual({ reason: 'duplicate upload' });
  });

  it('fails closed on an unknown target, missing origin, invalid receipt and transport loss', async () => {
    const client = (transport: (url: URL, headers: Headers, body: string, signal: AbortSignal) => Promise<Response>) =>
      createNativePortalAttachmentCommandClient(parsed(), transport);
    await expect(
      client(vi.fn()).withdraw(portalIncoming(), 'other', 'link-1', {
        reason: 'duplicate upload',
        key: 'withdraw-key-1',
      }),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_COMMAND_AUTHORITY_INVALID', status: 403 });
    const noOrigin = portalIncoming();
    noOrigin.delete('origin');
    await expect(
      client(vi.fn()).withdraw(noOrigin, 'acme', 'link-1', {
        reason: 'duplicate upload',
        key: 'withdraw-key-1',
      }),
    ).rejects.toMatchObject({ code: 'ORIGIN_FORBIDDEN', status: 403 });
    await expect(
      client(vi.fn().mockResolvedValue(ok({ data: statusRow }))).withdraw(
        portalIncoming(),
        'acme',
        'link-1',
        { reason: 'duplicate upload', key: 'withdraw-key-1' },
      ),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_COMMAND_RESPONSE_INVALID' });
    await expect(
      client(vi.fn().mockRejectedValue(new Error('connect ECONNREFUSED'))).withdraw(
        portalIncoming(),
        'acme',
        'link-1',
        { reason: 'duplicate upload', key: 'withdraw-key-1' },
      ),
    ).rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_COMMAND_UNAVAILABLE', status: 503 });
  });
});


describe('shared Files link content transport', () => {
  const rendered = {
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority.revision),
    'x-erpx-context-assignment-version': String(actor.authority.assignmentVersion),
  };

  it('sends the selected context to the private path and keeps only the public Project headers', async () => {
    const headers = {
      'content-type': 'image/webp',
      'content-disposition': "inline; filename*=UTF-8''preview.webp",
      'cache-control': 'private, no-store',
      'x-content-type-options': 'nosniff',
      'content-security-policy': "sandbox; default-src 'none'",
      'accept-ranges': 'none',
    };
    const bytes = Uint8Array.of(0, 22, 254);
    const transport = vi.fn().mockResolvedValue(new Response(bytes, {
      headers: { ...headers, 'x-erpx-checksum-sha256': 'private', 'referrer-policy': 'no-referrer', 'x-erpx-link-content-owner': 'project' },
    }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const response = await client.sharedLinkContent(incoming({
      ...rendered, 'x-erpx-project-context-missing': '1', origin: 'https://acme.example.com',
    }), actor, 'acme', 'link/opaque', 'preview');
    expect(new Uint8Array(await response!.arrayBuffer())).toEqual(bytes);
    expect(Object.fromEntries(response!.headers)).toEqual(headers);
    const [method, url, privateHeaders, body] = transport.mock.calls[0]!;
    expect(method).toBe('GET');
    expect(url.pathname + url.search).toBe('/api/v1/holdings/acme/attachment-links/link%2Fopaque/shared-link-content?variant=preview');
    expect(privateHeaders.get('cookie')).toBe('__Host-erpx-product=session');
    expect(privateHeaders.get('origin')).toBe('https://acme.example.com');
    expect(privateHeaders.get('x-erpx-project-context-missing')).toBeNull();
    for (const [name, value] of Object.entries(rendered))
      expect(privateHeaders.get(name)).toBe(value);
    expect(body).toBeUndefined();
  });

  it('allows fallback only for 204 and captures missing or stale rendered context', async () => {
    const transport = vi.fn()
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
      .mockResolvedValueOnce(Response.json({ error: { code: 'ATTACHMENT_LINK_NOT_FOUND', message: 'File link not found.' } }, { status: 404, headers: { 'x-erpx-link-content-owner': 'project' } }))
      .mockResolvedValueOnce(Response.json({ error: { code: 'NATIVE_PROJECTS_CONTEXT_CHANGED', message: 'Work context changed.' } }, { status: 409, headers: { 'x-erpx-link-content-owner': 'project' } }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    await expect(client.sharedLinkContent(incoming(), actor, 'acme', 'generic', 'original')).resolves.toBeUndefined();
    await expect(client.sharedLinkContent(incoming(rendered), actor, 'acme', 'project', 'original'))
      .rejects.toMatchObject({ code: 'ATTACHMENT_LINK_NOT_FOUND', status: 404 });
    await expect(client.sharedLinkContent(incoming({ ...rendered, 'x-erpx-context-revision': '6' }), actor, 'acme', 'project', 'original'))
      .rejects.toMatchObject({ code: 'NATIVE_PROJECTS_CONTEXT_CHANGED', status: 409 });
    expect(transport.mock.calls.map(([, , headers]) => headers.get('x-erpx-project-context-missing')))
      .toEqual(['1', null, '1']);
  });

  it('rejects Project bodies larger than 10 MiB', async () => {
    const transport = vi.fn().mockResolvedValue(new Response(new Uint8Array(10 * 1024 * 1024 + 1), { headers: { 'x-erpx-link-content-owner': 'project' } }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    await expect(client.sharedLinkContent(incoming(rendered), actor, 'acme', 'project', 'original'))
      .rejects.toMatchObject({ code: 'NATIVE_PROJECTS_RESPONSE_LIMIT' });
  });
  it('passes selected Field and Finance errors through while keeping selection errors typed', async () => {
    const error = { error: { code: 'ATTACHMENT_NOT_FOUND', message: 'Evidence not found.' } };
    const transport = vi.fn()
      .mockResolvedValueOnce(Response.json(error, { status: 404, headers: { 'x-erpx-link-content-owner': 'financeJournal' } }))
      .mockResolvedValueOnce(Response.json(error, { status: 404 }))
      .mockResolvedValueOnce(new Response(null, { status: 204, headers: { 'x-erpx-link-content-owner': 'field' } }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const response = await client.sharedLinkContent(incoming(rendered), actor, 'acme', 'journal', 'original');
    expect(response?.status).toBe(404);
    expect(response?.headers.get('x-erpx-link-content-owner')).toBeNull();
    expect(await response?.json()).toEqual(error);
    await expect(client.sharedLinkContent(incoming(rendered), actor, 'acme', 'unknown', 'original'))
      .rejects.toMatchObject({ code: 'ATTACHMENT_NOT_FOUND', status: 404 });
    await expect(client.sharedLinkContent(incoming(rendered), actor, 'acme', 'field', 'original'))
      .rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_RESPONSE_INVALID', status: 503 });
  });

  it('sends only the private limit marker for oversized Origin', async () => {
    const transport = vi.fn().mockResolvedValue(new Response(null, { status: 204 }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    await expect(client.sharedLinkContent(incoming({
      ...rendered, origin: 'a'.repeat(8193), 'x-erpx-link-content-owner': 'field',
    }), actor, 'acme', 'generic', 'original')).resolves.toBeUndefined();
    const [, , headers] = transport.mock.calls[0]!;
    expect(headers.get('origin')).toBeNull();
    expect(headers.get('x-erpx-specialized-origin-over-limit')).toBe('1');
    expect(headers.get('x-erpx-link-content-owner')).toBeNull();
  });

  it('keeps Supplier Bill headers public and trusts only server-generated feature hints', async () => {
    vi.stubEnv('ERPX_ATTACHMENTS_V2', 'true');
    vi.stubEnv('ERPX_ATTACHMENTS_READ_ONLY', 'false');
    const headers = {
      'content-type': 'text/csv',
      'content-disposition': "attachment; filename*=UTF-8''supplier.csv",
      'cache-control': 'private, no-store',
      'x-content-type-options': 'nosniff',
      'accept-ranges': 'none',
    };
    const transport = vi.fn()
      .mockResolvedValueOnce(new Response('name,amount\nfee,100\n', {
        headers: { ...headers, 'x-erpx-link-content-owner': 'supplier-bill', 'x-erpx-checksum-sha256': 'private' },
      }))
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
      .mockResolvedValueOnce(new Response(null, { status: 204 }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const browser = incoming({
      'x-erpx-supplier-bill-link-disabled': '1', 'x-erpx-supplier-bill-attachment-id': 'forged',
    });
    const response = await client.sharedLinkContent(browser, actor, 'acme', 'supplier', 'original');
    expect(await response?.text()).toBe('name,amount\nfee,100\n');
    expect(Object.fromEntries(response!.headers)).toEqual(headers);

    vi.stubEnv('ERPX_ATTACHMENTS_V2', 'false');
    vi.stubEnv('ERPX_ATTACHMENTS_READ_ONLY', 'true');
    await expect(client.sharedLinkContent(browser, actor, 'acme', 'generic', 'original')).resolves.toBeUndefined();
    vi.stubEnv('ERPX_ATTACHMENTS_READ_ONLY', 'false');
    await expect(client.sharedLinkContent(browser, actor, 'acme', 'generic', 'original')).resolves.toBeUndefined();
    expect(transport.mock.calls.map(([, , privateHeaders]) =>
      privateHeaders.get('x-erpx-supplier-bill-link-disabled'))).toEqual([null, null, '1']);
    for (const [, , privateHeaders] of transport.mock.calls)
      expect(privateHeaders.get('x-erpx-supplier-bill-attachment-id')).toBeNull();
  });

  it('keeps selected Supplier Bill denials typed and distinct from fallback', async () => {
    for (const [status, code, message] of [
      [404, 'ATTACHMENTS_DISABLED', 'The attachment platform is not enabled for this release.'],
      [423, 'ATTACHMENT_NOT_AVAILABLE', 'The file is still quarantined or was rejected.'],
      [503, 'FILE_UNAVAILABLE', 'The private file is temporarily unavailable.'],
    ] as const) {
      const transport = vi.fn().mockResolvedValue(Response.json({ error: { code, message } }, {
        status, headers: { 'x-erpx-link-content-owner': 'supplier-bill' },
      }));
      const client = createNativeAttachmentReadClient(parsed(), transport);
      const result = client.sharedLinkContent(incoming(rendered), actor, 'acme', 'supplier', 'original');
      await expect(result).rejects.toBeInstanceOf(NativeSupplierBillLinkContentError);
      await expect(result).rejects.toMatchObject({ status, code, message });
    }
  });

  it('binds attachment-ID candidates to the expected source and retains direct 204 and denials', async () => {
    vi.stubEnv('ERPX_ATTACHMENTS_V2', 'false');
    vi.stubEnv('ERPX_ATTACHMENTS_READ_ONLY', 'false');
    const transport = vi.fn()
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
      .mockResolvedValueOnce(Response.json({
        error: { code: 'SUPPLIER_BILL_FILE_READ_CHANGED', message: 'The attachment changed.' },
      }, { status: 409 }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const browser = incoming({
      'x-erpx-supplier-bill-attachment-id': 'forged', 'x-erpx-supplier-bill-link-disabled': '1',
    });
    const attachmentId = 'attachment/ค่า+%';
    await expect(client.supplierBillLinkContent(browser, actor, 'acme', 'link/opaque', 'preview', attachmentId))
      .resolves.toBeNull();
    await expect(client.supplierBillLinkContent(browser, actor, 'acme', 'changed', 'original', attachmentId))
      .rejects.toMatchObject({ status: 409, code: 'SUPPLIER_BILL_FILE_READ_CHANGED', message: 'The attachment changed.' });
    const [method, url, privateHeaders, body] = transport.mock.calls[0]!;
    expect(method).toBe('GET');
    expect(url.pathname + url.search).toBe('/api/v1/holdings/acme/attachment-links/link%2Fopaque/shared-supplier-bill-content?variant=preview');
    expect(privateHeaders.get('x-erpx-supplier-bill-attachment-id')).toBe(encodeURIComponent(attachmentId));
    expect(privateHeaders.get('x-erpx-supplier-bill-link-disabled')).toBeNull();
    expect(privateHeaders.get('x-erpx-project-context-missing')).toBeNull();
    expect(privateHeaders.get('x-erpx-context-company')).toBe(actor.companyId);
    expect(body).toBeUndefined();
  });

  it('verifies specialized bytes, media type, and UTF-8 filename for every native owner', async () => {
    const bytes = Uint8Array.of(0, 22, 254);
    const checksum = createHash('sha256').update(bytes).digest('hex');
    const disposition = `inline; filename*=UTF-8''preview-${encodeURIComponent('งาน'.repeat(85))}`;
    const wire = {
      'content-type': 'image/webp',
      'content-disposition': disposition,
      'x-erpx-checksum-sha256': checksum,
    };
    const transport = vi.fn();
    const client = createNativeAttachmentReadClient(parsed(), transport);
    for (const owner of ['field', 'financeJournal', 'financePayment']) {
      transport.mockResolvedValueOnce(new Response(bytes, { headers: { ...wire, 'x-erpx-link-content-owner': owner } }));
      const response = await client.sharedLinkContent(incoming(rendered), actor, 'acme', 'link', 'preview');
      expect(new Uint8Array(await response!.arrayBuffer())).toEqual(bytes);
      expect(response?.headers.get('content-disposition')).toBe(disposition);
      expect(response?.headers.get('content-security-policy')).toBe("sandbox; default-src 'none'");
      expect(response?.headers.get('x-erpx-checksum-sha256')).toBeNull();
    }
    for (const invalid of [
      { 'content-type': 'text/html' },
      { 'content-disposition': "inline; filename*=UTF-8''unsafe%0D.webp" },
      { 'content-disposition': "inline; filename*=UTF-8''unsafe%FF.webp" },
      { 'content-disposition': "inline; filename*=UTF-8''unsafe%ZZ.webp" },
      { 'content-disposition': "attachment; filename*=UTF-8''file.webp" },
      { 'x-erpx-checksum-sha256': '0'.repeat(64) },
    ]) {
      transport.mockResolvedValueOnce(new Response(bytes, { headers: { ...wire, ...invalid, 'x-erpx-link-content-owner': 'field' } }));
      await expect(client.sharedLinkContent(incoming(rendered), actor, 'acme', 'link', 'preview'))
        .rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_RESPONSE_INVALID', status: 503 });
    }
  });

  it('verifies generic content through the verified owner branch', async () => {
    const headers = {
      'content-type': 'text/csv',
      'content-disposition': "attachment; filename*=UTF-8''supplier.csv",
      'cache-control': 'private, no-store',
      'x-content-type-options': 'nosniff',
      'accept-ranges': 'none',
    };
    const transport = vi.fn()
      .mockResolvedValueOnce(new Response('name,amount\nfee,100\n', {
        headers: { ...headers, 'x-erpx-link-content-owner': 'generic', 'x-erpx-checksum-sha256': 'private' },
      }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    const response = await client.sharedLinkContent(incoming(rendered), actor, 'acme', 'generic', 'original');
    expect(await response?.text()).toBe('name,amount\nfee,100\n');
    expect(Object.fromEntries(response!.headers)).toEqual(headers);
  });

  it('keeps selected generic denials typed and distinct from fallback', async () => {
    for (const [status, code, message] of [
      [404, 'ATTACHMENT_LINK_NOT_FOUND', 'File link not found.'],
      [423, 'ATTACHMENT_NOT_AVAILABLE', 'The file is still quarantined or rejected.'],
    ] as const) {
      const transport = vi.fn().mockResolvedValue(Response.json({ error: { code, message } }, {
        status, headers: { 'x-erpx-link-content-owner': 'generic' },
      }));
      const client = createNativeAttachmentReadClient(parsed(), transport);
      const result = client.sharedLinkContent(incoming(rendered), actor, 'acme', 'generic', 'original');
      await expect(result).rejects.toBeInstanceOf(NativeGenericLinkContentError);
      await expect(result).rejects.toMatchObject({ status, code, message });
    }
    const transport = vi.fn().mockResolvedValue(new Response(null, {
      status: 204, headers: { 'x-erpx-link-content-owner': 'generic' },
    }));
    const client = createNativeAttachmentReadClient(parsed(), transport);
    await expect(client.sharedLinkContent(incoming(rendered), actor, 'acme', 'generic', 'original'))
      .rejects.toMatchObject({ code: 'NATIVE_ATTACHMENT_READ_RESPONSE_INVALID' });
  });
});
