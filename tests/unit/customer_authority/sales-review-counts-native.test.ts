import { createServer, type IncomingMessage } from 'node:http';
import { once } from 'node:events';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

vi.mock('server-only', () => ({}));
import { nativeSalesCustomerReviewCounts } from '../../../modules/customer-authority/ui/src/lib/sales-review-counts';

const key = 'ERPX_NATIVE_CUSTOMER_AUTHORITY_READ_CONFIG';
const host = 'acme.example.test';
const actor = {
  holdingSlug: 'acme', companyId: 'selected-company', assignmentId: 'scoped-assignment',
  authority: { revision: 8, assignmentVersion: 4 },
  scope: { kind: 'department', branchSlug: 'bangkok', departmentSlug: 'sales-ops' },
} as WorkContext;
const headers = new Headers({
  host, cookie: 'erpx_session=signed-fixture', 'x-erpx-context-company': 'forged',
  'x-erpx-workspace-branch': 'forged',
});
const reviews = [
  { kind: 'identity', count: 2 },
  { kind: 'duplicates', count: 1 },
  { kind: 'access', count: 0 },
];

afterEach(() => vi.unstubAllEnvs());

async function withNative<T>(body: unknown, check: (seen: IncomingMessage[]) => Promise<T>, status = 200): Promise<T> {
  const seen: IncomingMessage[] = [];
  const server = createServer((request, response) => {
    seen.push(request);
    response.writeHead(status, { 'Content-Type': 'application/json' });
    response.end(JSON.stringify(body));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  try {
    const address = server.address();
    if (!address || typeof address === 'string') throw Error('Expected test TCP address');
    vi.stubEnv(key, JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${address.port}`, timeoutMs: 1000,
      holdings: [{ origin: `https://${host}`, holdingSlug: 'acme', companyId: 'configured-default' }],
    }));
    return await check(seen);
  } finally {
    server.close();
    await once(server, 'close');
  }
}

describe('native sales customer review counts bridge', () => {
  it('fails closed with 503 when the native configuration is absent', async () => {
    vi.stubEnv(key, undefined);
    vi.stubEnv('ERPX_DEV_NATIVE_API', undefined);
    await expect(nativeSalesCustomerReviewCounts(actor, headers)).rejects.toMatchObject({
      status: 503, code: 'CUSTOMER_SALES_REVIEW_COUNTS_UNAVAILABLE',
    });
  });

  it('reads the exact owner payload without preparing any SQL', async () => {
    await withNative({ data: { reviews } }, async seen => {
      expect(await nativeSalesCustomerReviewCounts(actor, headers)).toEqual(reviews);
      expect(seen).toHaveLength(1);
      expect(seen[0]).toMatchObject({
        method: 'GET', url: '/api/v1/holdings/acme/customer-reviews/counts',
        headers: {
          host, cookie: 'erpx_session=signed-fixture',
          'x-erpx-context-company': 'selected-company',
          'x-erpx-context-assignment': 'scoped-assignment',
          'x-erpx-context-revision': '8',
          'x-erpx-context-assignment-version': '4',
          'x-erpx-workspace-branch': 'bangkok',
          'x-erpx-workspace-department': 'sales-ops',
        },
      });
      await expect(nativeSalesCustomerReviewCounts(actor, new Headers({ host }))).rejects.toMatchObject({ status: 503 });
      expect(seen).toHaveLength(1);
    });
  });

  it('fails closed on a partial or open review kind set', async () => {
    await withNative({ data: { reviews: [reviews[0], reviews[1]] } }, async () => {
      await expect(nativeSalesCustomerReviewCounts(actor, headers)).rejects.toMatchObject({
        status: 503, code: 'CUSTOMER_SALES_REVIEW_COUNTS_UNAVAILABLE',
      });
    });
  });

  it('propagates stale native authority without a TypeScript fallback', async () => {
    await withNative({ error: { code: 'WORK_CONTEXT_CHANGED', message: 'Choose a current role.' } }, async () => {
      await expect(nativeSalesCustomerReviewCounts(actor, headers)).rejects.toMatchObject({
        status: 409, code: 'WORK_CONTEXT_CHANGED', message: 'Choose a current role.',
      });
    }, 409);
  });
});
