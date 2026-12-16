import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { nativeSupplierBillDetail } from '../../../modules/finance/ui/src/adapters/server/native-supplier-bill';
import type { NativeJournalPageContext } from '../../../modules/finance/ui/src/adapters/server/native-journal-page';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = () => read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts');

const actor = {
  userId: 'reader', holdingId: 'h001', holdingSlug: 'acme', companyId: 'company',
  branchId: null, departmentId: null, assignmentId: 'grant', role: 'finance',
  assignmentScope: 'holding', scope: { kind: 'holding' },
  authority: { revision: 7, assignmentVersion: 3 }, modules: ['finance'],
  iam: { permissions: ['finance.read', 'module.finance.read'] },
} as NativeJournalPageContext;
const context = {
  userId: 'reader', holdingId: 'h001', companyId: 'company', branchId: null,
  departmentId: null, branchSlug: null, departmentSlug: null, assignmentId: 'grant',
  assignmentVersion: 3, revision: 7, expiresAt: 1800000000000, modules: ['finance'],
  permissions: ['finance.read', 'module.finance.read'],
};
const data = {
  invoice: { id: 'bill-1', kind: 'payable', total: '10.00', outstanding: '10.00' },
  lines: [{ id: 'line-1', amount_minor: 1000 }], lineHistory: [], allocations: [],
  thaiDocuments: [], journal: null,
};
const env = 'ERPX_NATIVE_FINANCE_SUPPLIER_BILL_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const request = () => new Request('https://acme.example.test/api/v1/holdings/acme/finance/payables/bill-1', {
  headers: { host: 'acme.example.test', cookie: 'opaque' },
});

afterEach(() => vi.unstubAllEnvs());

describe('finance catch-all payables detail cutover', () => {
  it('returns the native supplier-bill detail directly with no TypeScript fallback', () => {
    const branch = route().split('\n').find((line) => line.includes('"payables"') && line.includes('parts.length===2'));
    expect(branch).toBeDefined();
    expect(branch).toContain('return nativeSupplierBillDetail(request,actor,holdingSlug,parts[1]);');
    expect(branch).not.toContain('getInvoice');
    // Second row (1a) removed the last getInvoice call from the invoices/{id} hybrid.
    expect(route().match(/getInvoice\(actor/g) ?? []).toHaveLength(0);
  });

  it('pins the mounted Rust route and the present gateway template', () => {
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payables/{id}"');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('get(supplier_bill_detail::<C>)');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_journal_read_router(');
    expect(read('scripts/local/native-api-paths.json')).toContain('finance/payables');
  });

  it('always returns a Response so no TS branch can execute', async () => {
    vi.stubEnv(env, config(43117));
    const bad = await nativeSupplierBillDetail(request(), actor, 'acme', 'a/b');
    expect(bad).toBeInstanceOf(Response);
    expect(bad.status).toBe(404);
    expect(await bad.json()).toMatchObject({ error: { code: 'NOT_FOUND' } });

    vi.unstubAllEnvs();
    delete process.env[env];
    const closed = await nativeSupplierBillDetail(request(), actor, 'acme', 'bill-1');
    expect(closed).toBeInstanceOf(Response);
    expect(closed.status).toBe(503);
    expect(await closed.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
  });

  it('reads the exact Rust payables route over loopback and returns its payload', async () => {
    const server = createServer((req, res) => {
      expect(req.method).toBe('GET');
      expect(req.url).toBe('/api/v1/holdings/acme/finance/payables/bill-1');
      expect(req.headers['x-erpx-context-company']).toBe('company');
      expect(req.headers['x-erpx-context-assignment-version']).toBe('3');
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data, context }));
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    try {
      const address = server.address();
      if (!address || typeof address === 'string') throw new Error('missing port');
      vi.stubEnv(env, config(address.port));
      const reply = await nativeSupplierBillDetail(request(), actor, 'acme', 'bill-1');
      expect(reply.status).toBe(200);
      expect(await reply.json()).toEqual({ data, context });
    } finally {
      await new Promise<void>((resolve, reject) => server.close((error) => (error ? reject(error) : resolve())));
    }
  });
});
