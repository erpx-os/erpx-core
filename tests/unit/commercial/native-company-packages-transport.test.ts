import { afterEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  nativeCompanyPackagesFailure,
  NativeCompanyPackagesError,
} from '../../../modules/commercial/server/src/adapters/native-company-packages';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  createNativePackageGrantsClient,
  nativePackageGrantsConfigured,
  nativePackageGrantsConfiguration,
  nativePackageGrantsFailure,
  NativePackageGrantsError,
  type NativePackageGrantActor,
} from '../../../modules/platform-administration/ui/src/adapters/server/native-platform-administration';

describe('native Commercial package transport', () => {
  it('the TS company-packages client is deleted; bounded HTTP and failure mapping remain', () => {
    const source = readFileSync(
      resolve(process.cwd(), 'modules/commercial/server/src/adapters/native-company-packages.ts'),
      'utf8',
    );
    expect(source).not.toContain('createNativeCompanyPackagesClient');
    expect(source).not.toContain('nativeCompanyPackagesConfiguration');
    expect(source).not.toContain('nativeCompanyPackagesConfigured');
    expect(source).toContain('export function directHttp(');
    expect(source).toContain('export function nativeCompanyPackagesFailure(');
  });

  it('maps bounded owner failures to explicit API errors', () => {
    const cases: [number, string, number, string][] = [
      [503, 'NATIVE_COMMERCIAL_UNAVAILABLE', 503, 'NATIVE_COMMERCIAL_UNAVAILABLE'],
      [409, 'COMMERCIAL_PURCHASE_CHANGED', 409, 'COMMERCIAL_PURCHASE_CHANGED'],
      [422, 'COMMERCIAL_REQUEST_INVALID', 422, 'COMMERCIAL_REQUEST_INVALID'],
      [401, 'UNAUTHENTICATED', 401, 'UNAUTHENTICATED'],
      [404, 'NOT_FOUND', 404, 'NOT_FOUND'],
    ];
    for (const [status, code, expectedStatus, expectedCode] of cases) {
      const failure = nativeCompanyPackagesFailure(new NativeCompanyPackagesError(code, status));
      expect(failure).toMatchObject({ status: expectedStatus, code: expectedCode });
    }
    expect(
      nativeCompanyPackagesFailure(
        new NativeCompanyPackagesError('NATIVE_COMMERCIAL_CONFIGURATION_INVALID'),
      ),
    ).toMatchObject({ status: 503, code: 'NATIVE_COMMERCIAL_UNAVAILABLE' });
    expect(nativeCompanyPackagesFailure(new Error('unknown'))).toBeUndefined();
  });
});

const grantActor: NativePackageGrantActor = {
  userId: 'operator',
  platformAssignmentId: 'platform-assignment',
  platformRole: 'platform_admin',
  roleRevision: 7,
  modules: ['commercial'],
  permissions: ['platform.commercial.manage'],
};
const grantConfig = (overrides: Record<string, unknown> = {}) =>
  JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44991',
    timeoutMs: 1000,
    holdings: [
      { origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' },
    ],
    ...overrides,
  });
const grantIncoming = (overrides: Record<string, string> = {}) =>
  new Headers({
    host: 'acme.example.test',
    cookie: '__Host-erpx-product=session',
    origin: 'https://acme.example.test',
    ...overrides,
  });
const grantBody = () =>
  JSON.stringify({
    holdingId: 'h001',
    request: {
      companyId: 'company',
      expectedRevision: 'a'.repeat(64),
      idempotencyKey: 'package-grant-command-0001',
      changes: [
        {
          expectedVersion: 1,
          grant: {
            companyId: 'company',
            packageId: 'legal',
            packageVersion: 1,
            state: 'active',
            startsAt: 0,
            endsAt: null,
            version: 2,
            reason: 'Reviewed change',
            evidence: 'Reviewed owner evidence',
          },
        },
      ],
    },
  });
const grantReview = {
  comparison: {
    companyId: 'company',
    expectedRevision: 'a'.repeat(64),
    changes: [
      {
        expectedVersion: 1,
        grant: {
          companyId: 'company',
          packageId: 'legal',
          packageVersion: 1,
          state: 'active',
          startsAt: 0,
          endsAt: null,
          version: 2,
          reason: 'Reviewed change',
          evidence: 'Reviewed owner evidence',
        },
      },
    ],
    before: [],
    after: [],
  },
  request: JSON.parse(grantBody()).request,
  review: { token: 'review-token', expiresAt: 1000 },
};
const grantContext = {
  userId: grantActor.userId,
  holdingId: 'h001',
  holdingSlug: 'acme',
  platformAssignmentId: grantActor.platformAssignmentId,
  platformRole: grantActor.platformRole,
  roleRevision: grantActor.roleRevision,
};
const grantOk = (value: unknown) =>
  new Response(JSON.stringify(value), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });

describe('native Commercial package grant transport', () => {
  afterEach(() => {
    delete process.env.ERPX_NATIVE_COMMERCIAL_CONFIG;
    vi.unstubAllEnvs();
  });

  it('is selected only by the established native Commercial configuration name', () => {
    delete process.env.ERPX_NATIVE_COMMERCIAL_CONFIG;
    expect(nativePackageGrantsConfigured()).toBe(false);
    vi.stubEnv('ERPX_NATIVE_COMMERCIAL_CONFIG', grantConfig());
    expect(nativePackageGrantsConfigured()).toBe(true);
    expect(nativePackageGrantsConfiguration(grantConfig()).holdings[0]!.holdingSlug).toBe('acme');
    expect(() => nativePackageGrantsConfiguration('{')).toThrow(NativePackageGrantsError);
    expect(() =>
      nativePackageGrantsConfiguration(
        grantConfig({ privateBaseUrl: 'http://127.0.0.1:3100' }),
      ),
    ).toThrow(NativePackageGrantsError);
  });

  it('forwards the exact host, origin, cookie, assignment and body without minting authority', async () => {
    let seen:
      | { method: string; url: URL; headers: Headers; body: string | undefined }
      | undefined;
    const transport = vi.fn(async (method: string, url: URL, headers: Headers, body: string) => {
      seen = { method, url, headers, body };
      return grantOk({ data: grantReview, context: grantContext });
    });
    const client = createNativePackageGrantsClient(JSON.parse(grantConfig()), transport as never);
    const data = await client.preview(grantIncoming(), grantActor, grantBody());
    expect(data).toEqual(grantReview);
    expect(seen?.method).toBe('POST');
    expect(seen?.url.pathname).toBe(
      '/api/v1/platform/commercial/package-grants/batches/preview',
    );
    expect(seen?.headers.get('host')).toBe('acme.example.test');
    expect(seen?.headers.get('origin')).toBe('https://acme.example.test');
    expect(seen?.headers.get('cookie')).toBe('__Host-erpx-product=session');
    expect(seen?.headers.get('x-erpx-platform-assignment')).toBe('platform-assignment');
    expect(seen?.headers.get('x-erpx-platform-role')).toBe('platform_admin');
    expect(seen?.headers.get('x-erpx-context-revision')).toBe('7');
    expect(seen?.headers.get('idempotency-key')).toBeNull();
    expect(seen?.body).toBe(grantBody());
  });

  it('requires and forwards the reviewed Idempotency-Key for apply', async () => {
    let seen: Headers | undefined;
    const transport = vi.fn(async (_method: string, _url: URL, headers: Headers) => {
      seen = headers;
      return grantOk({ data: { receipt: grantReview.comparison }, context: grantContext });
    });
    const client = createNativePackageGrantsClient(JSON.parse(grantConfig()), transport as never);
    const data = await client.apply(
      grantIncoming(),
      grantActor,
      grantBody(),
      'package-grant-command-0001',
    );
    expect(data).toEqual({ receipt: grantReview.comparison });
    expect(seen?.get('idempotency-key')).toBe('package-grant-command-0001');
    await expect(
      client.apply(grantIncoming(), grantActor, grantBody(), 'short'),
    ).rejects.toMatchObject({ code: 'NATIVE_COMMERCIAL_REQUEST_INVALID' });
  });

  it('rejects a foreign origin and a context that does not bind the current authority', async () => {
    const transport = vi.fn().mockResolvedValue(
      grantOk({
        data: grantReview,
        context: { ...grantContext, platformAssignmentId: 'another-assignment' },
      }),
    );
    const client = createNativePackageGrantsClient(JSON.parse(grantConfig()), transport as never);
    await expect(
      client.preview(
        grantIncoming({ origin: 'https://evil.example.test' }),
        grantActor,
        grantBody(),
      ),
    ).rejects.toMatchObject({ code: 'ORIGIN_FORBIDDEN', status: 403 });
    await expect(client.preview(grantIncoming(), grantActor, grantBody())).rejects.toMatchObject({
      code: 'NATIVE_COMMERCIAL_CONTEXT_CHANGED',
    });
  });

  it('surfaces a configured owner failure instead of falling back to TypeScript', async () => {
    for (const [status, code, expectedStatus, expectedCode] of [
      [403, 'FRESH_MFA_REQUIRED', 403, 'FRESH_MFA_REQUIRED'],
      [409, 'PACKAGE_REVIEW_CHANGED', 409, 'PACKAGE_REVIEW_CHANGED'],
      [422, 'VALIDATION_FAILED', 422, 'VALIDATION_FAILED'],
      [401, 'UNAUTHENTICATED', 401, 'UNAUTHENTICATED'],
      [503, 'COMMERCIAL_UNAVAILABLE', 503, 'NATIVE_COMMERCIAL_UNAVAILABLE'],
    ] as const) {
      const transport = vi.fn().mockResolvedValue(
        new Response(JSON.stringify({ error: { code, message: 'Synthetic owner failure.' } }), {
          status,
          headers: { 'content-type': 'application/json' },
        }),
      );
      const client = createNativePackageGrantsClient(JSON.parse(grantConfig()), transport as never);
      try {
        await client.preview(grantIncoming(), grantActor, grantBody());
        expect.unreachable();
      } catch (error) {
        expect(error).toBeInstanceOf(NativePackageGrantsError);
        expect(nativePackageGrantsFailure(error)).toMatchObject({
          status: expectedStatus,
          code: expectedCode,
        });
      }
    }
    expect(
      nativePackageGrantsFailure(
        new NativePackageGrantsError('NATIVE_COMMERCIAL_CONFIGURATION_INVALID'),
      ),
    ).toMatchObject({ status: 503, code: 'NATIVE_COMMERCIAL_UNAVAILABLE' });
    expect(nativePackageGrantsFailure(new Error('unknown'))).toBeUndefined();
  });
});
