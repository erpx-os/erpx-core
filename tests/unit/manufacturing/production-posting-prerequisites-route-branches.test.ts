import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import {
  nativeManufacturingPostingPrerequisites,
  nativeManufacturingPostingPrerequisitesAvailable,
} from '../../../modules/manufacturing/ui/src/adapters/server/native-manufacturing-posting-prerequisites';
import type { WorkContext } from '../../../modules/identity-access/server/src/domain/authorization';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'modules/manufacturing/ui/src/routes/api/v1/holdings/[holdingSlug]/production/posting-setup/[...path]/route.ts';
const env = 'ERPX_NATIVE_MANUFACTURING_POSTING_CONFIG';
const config = (port: number) =>
  JSON.stringify({
    privateBaseUrl: `http://127.0.0.1:${port}`,
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
  });
const actor = {
  userId: 'reader',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'grant',
  authority: { revision: 7, assignmentVersion: 3 },
  scope: { kind: 'holding' },
} as unknown as WorkContext;
const request = () =>
  new Request('https://acme.example.test/api/v1/holdings/acme/production/posting-setup/prerequisites', {
    headers: { host: 'acme.example.test', cookie: 'opaque' },
  });
const view = {
  companyId: 'company',
  available: true,
  configured: false,
  contextKey: 'a'.repeat(64),
  canCreateChart: true,
  canCreateAccount: true,
  canCreatePeriod: true,
  canConfirmRate: false,
  functionalCurrency: 'THB',
  unsupportedExistingMapping: false,
  unavailableReason: null,
  charts: [{ id: 'chart', name: 'THB', baseCurrency: 'THB' }],
  accounts: [{ id: 'acc', chartId: 'chart', code: '1000', name: 'Cash', category: 'asset', currency: 'THB', controlKind: 'none' }],
  periods: [{ id: 'per', name: '2026', startDate: '2026-01-01', endDate: '2026-12-31', state: 'open', version: 0 }],
  rates: [{ id: 'rate', currency: 'USD', effectiveDate: '2026-01-01', currencyPerUsd: '36.5', confirmedAt: 100 }],
};
const listen = async (handler: RequestListener) => {
  const server = createServer(handler);
  await new Promise<void>((resolveListen) => server.listen(0, '127.0.0.1', resolveListen));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('missing port');
  return { server, port: address.port };
};
const close = (server: ReturnType<typeof createServer>) =>
  new Promise<void>((resolveClose, rejectClose) => server.close((error) => (error ? rejectClose(error) : resolveClose())));

afterEach(() => vi.unstubAllEnvs());

describe('OC66 C1 manufacturing posting prerequisites (native client swap landed)', () => {
  it('fails closed with 503 when the native config is absent', async () => {
    expect(nativeManufacturingPostingPrerequisitesAvailable()).toBe(false);
    await expect(nativeManufacturingPostingPrerequisites(request(), actor, 'acme')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_MANUFACTURING_UNAVAILABLE',
    });
  });

  it('reads the exact Rust prerequisites route over loopback and returns the retained view', async () => {
    const seen: { method?: string; url?: string; host?: string; company?: string | string[]; assignment?: string | string[]; revision?: string | string[]; assignmentVersion?: string | string[]; cookie?: string } = {};
    const { server, port } = await listen((req, res) => {
      seen.method = req.method;
      seen.url = req.url;
      seen.host = req.headers.host;
      seen.company = req.headers['x-erpx-context-company'];
      seen.assignment = req.headers['x-erpx-context-assignment'];
      seen.revision = req.headers['x-erpx-context-revision'];
      seen.assignmentVersion = req.headers['x-erpx-context-assignment-version'];
      seen.cookie = req.headers.cookie;
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: view }));
    });
    try {
      vi.stubEnv(env, config(port));
      expect(nativeManufacturingPostingPrerequisitesAvailable()).toBe(true);
      await expect(nativeManufacturingPostingPrerequisites(request(), actor, 'acme')).resolves.toEqual(view);
      expect(seen).toEqual({
        method: 'GET',
        url: '/api/v1/holdings/acme/production/posting-setup/prerequisites',
        host: 'acme.example.test',
        company: 'company',
        assignment: 'grant',
        revision: '7',
        assignmentVersion: '3',
        cookie: 'opaque',
      });
    } finally {
      await close(server);
    }
  });

  it('rejects a refs-only projection fail-closed until the composition backend enriches the view', async () => {
    const { server, port } = await listen((_req, res) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { charts: view.charts, accounts: view.accounts, periods: view.periods, rates: view.rates } }));
    });
    try {
      vi.stubEnv(env, config(port));
      await expect(nativeManufacturingPostingPrerequisites(request(), actor, 'acme')).rejects.toMatchObject({
        status: 502,
        code: 'NATIVE_MANUFACTURING_UNAVAILABLE',
      });
    } finally {
      await close(server);
    }
  });

  it('passes a Rust business error through unchanged', async () => {
    const { server, port } = await listen((_req, res) => {
      res.writeHead(422, { 'content-type': 'application/json' });
      res.end(
        JSON.stringify({
          error: { code: 'MANUFACTURING_POSTING_REQUEST_INVALID', message: 'Use one unambiguous Manufacturing posting prerequisites request.' },
        }),
      );
    });
    try {
      vi.stubEnv(env, config(port));
      await expect(nativeManufacturingPostingPrerequisites(request(), actor, 'acme')).rejects.toMatchObject({
        status: 422,
        code: 'MANUFACTURING_POSTING_REQUEST_INVALID',
      });
    } finally {
      await close(server);
    }
  });

  it('pins the owner Rust router and the native prerequisites route arm (swap landed)', () => {
    const http = read('modules/manufacturing/server/src/adapters/native_r3_posting_prereq_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/production/posting-setup/prerequisites"');
    expect(http).toContain('pub fn prerequisites_router');
    expect(read('modules/manufacturing/server/src/public/native_r3_posting_prereq.rs')).toContain('prerequisites_router');

    // Composition mount landed (b98a152b54); gateway pin + TS arm swap landed Train2 (R7W23).
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'erpx_manufacturing_server::public::native_r3_posting_prereq',
    );
    expect(read('scripts/local/native-api-paths.json')).toContain('"path": "production/posting-setup/prerequisites"');

    const route = read(routePath);
    expect(route).toContain("['profiles','existing'].includes(path[0])");
    expect(route).not.toContain('await nativeManufacturingPostingPrerequisites(request,actor,holdingSlug)');
    expect(route).toContain('await manufacturingPostingProfiles(actor)');
    expect(route).toContain('await manufacturingExistingPostingSetup(actor)');
    expect(route).toContain('await createManufacturingPostingChart(actor');
    expect(route).toContain('await createManufacturingPostingAccount(actor');
    expect(route).toContain('await createManufacturingPostingPeriod(actor');
    expect(route).toContain('await confirmManufacturingPostingRate(actor');
    expect(route).toContain('await confirmExistingManufacturingPostingSetup(actor');
    expect(route).toContain('nativeAccountingProfileCommand');
    expect(route).not.toContain('nativeManufacturingPostingPrerequisites');
  });
});
