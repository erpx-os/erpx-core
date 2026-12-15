import { readFile } from 'node:fs/promises';
import { describe, expect, it, vi, afterEach } from 'vitest';

vi.mock('server-only', () => ({}));
const { nativeRequest, enforcementMode } = vi.hoisted(() => ({
  nativeRequest: vi.fn(),
  enforcementMode: vi.fn(async () => 'shadow' as string),
}));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
vi.mock('@erpx/commercial-server/adapters/development-package-enforcement', () => ({
  talentPackageEnforcementMode: enforcementMode,
}));
vi.mock('@erpx/platform-catalogue/module-access', () => ({
  hasModuleAccess: () => true,
}));
vi.mock('@erpx/identity-access-ui/lib/permissions', () => ({
  hasPermission: () => true,
}));
vi.mock('@erpx/platform-runtime-ui/public/native/native-executive-evidence', () => ({
  recordExecutiveEvidenceAccess: vi.fn(),
}));
vi.mock('@erpx/pms-server/public/feature-availability', () => ({
  assertProductionModuleEnabled: vi.fn(),
}));
vi.mock('@erpx/platform-native-sdk/holding-target', () => ({
  nativeHoldingConfiguration: () => ({
    holdings: [],
    privateBaseUrl: 'http://127.0.0.1:44993',
    timeoutMs: 1000,
  }),
}));
vi.mock('@erpx/platform-runtime-server/public/http', () => ({
  ApiError: class ApiError extends Error {
    status: number;
    code: string;
    constructor(status: number, code: string, message: string) {
      super(message);
      this.status = status;
      this.code = code;
    }
  },
}));
vi.mock('@erpx/platform-shared-server/index', () => ({
  BusinessRuleError: class BusinessRuleError extends Error {
    status: number;
    code: string;
    constructor(status: number, code: string, message: string) {
      super(message);
      this.status = status;
      this.code = code;
    }
  },
}));
vi.mock('@erpx/platform-runtime-server/public/executive/access', () => ({
  currentAuthority: vi.fn(),
}));
vi.mock('@erpx/platform-runtime-server/public/executive/metrics', () => ({
  metricCatalogFor: vi.fn(),
}));
vi.mock('@erpx/platform-runtime-server/application/executive/talent-evidence', () => ({
  createTalentEvidenceApplication: vi.fn(() => ({})),
}));
vi.mock('@erpx/platform-runtime-server/domain/executive/talent-evidence', () => ({
  talentEvidenceMetrics: ['open-requisitions', 'application-stage-counts'],
  utcRange: (filters: { from: string; to: string }) => ({
    from: Date.parse(filters.from),
    toExclusive: Date.parse(filters.to) + 86400000,
  }),
}));

import { nativeTalentEvidenceSearch } from '../../../platform/runtime/server/src/adapters/executive/talent-evidence';

const ENV = 'ERPX_NATIVE_TALENT_READ_CONFIG';
const config = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44993',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
});

const actor = {
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company-1',
  userId: 'user-1',
  assignmentId: 'assignment-1',
  role: 'role-1',
  branchId: 'branch-1',
  departmentId: null,
  modules: {},
  iam: { permissions: ['records.read', 'records.review'] },
} as never;

const ok = (data: unknown) =>
  new Response(JSON.stringify({ data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });

afterEach(() => {
  vi.unstubAllGlobals();
  if (process.env[ENV] === undefined) delete process.env[ENV];
});

describe('runtime talent evidence/metrics cutover (cutover.runtime.talent-evidence-metrics)', () => {
  it('posts semantic search facts to the mounted evidence route with gate headers', async () => {
    process.env[ENV] = config;
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('shadow');
    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () => ok({ rows: [{ id: 'req-1', job_title: 'Engineer' }] }));
    const rows = await nativeTalentEvidenceSearch(actor, {
      metric: 'open-requisitions',
      query: 'eng',
      cursor: { jobTitle: 'Engineer', id: 'req-0' },
      limit: 2,
    });
    expect(rows).toEqual([{ id: 'req-1', job_title: 'Engineer' }]);
    expect(String(nativeRequest.mock.calls[0]![0])).toContain(
      '/api/v1/holdings/acme/talent/executive-evidence/open-requisitions/search',
    );
    const init = nativeRequest.mock.calls[0]![1] as { method: string; headers: Record<string, string>; body: string };
    expect(init.method).toBe('POST');
    expect(init.headers).toMatchObject({
      host: 'acme.example.com',
      'x-erpx-context-company': 'company-1',
      'x-erpx-context-actor': 'user-1',
      'x-erpx-context-assignment': 'assignment-1',
      'x-erpx-context-role': 'role-1',
      'x-erpx-context-branch': 'branch-1',
      'x-erpx-talent-enforcement': 'shadow',
      'x-erpx-talent-module': '1',
      'x-erpx-records-read': '1',
      'x-erpx-records-review': '1',
    });
    expect(init.headers).not.toHaveProperty('x-erpx-context-department');
    expect(JSON.parse(init.body)).toEqual({
      limit: 2,
      query: 'eng',
      cursor: { jobTitle: 'Engineer', id: 'req-0' },
    });
    expect(nativeRequest.mock.calls[0]![2]).toBe(1000);
  });

  it('forwards the enforced gate denial code and fails closed unconfigured or malformed', async () => {
    process.env[ENV] = config;
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('enforced');
    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () =>
      new Response(
        JSON.stringify({
          error: {
            code: 'METRIC_SOURCE_UNAVAILABLE',
            message: 'Recruitment history and current reviewer authority are required.',
          },
        }),
        { status: 403, headers: { 'content-type': 'application/json' } },
      ),
    );
    await expect(
      nativeTalentEvidenceSearch(actor, { metric: 'open-requisitions', limit: 1 }),
    ).rejects.toMatchObject({ code: 'METRIC_SOURCE_UNAVAILABLE', status: 403 });

    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () => ok({ rows: 'nope' }));
    await expect(
      nativeTalentEvidenceSearch(actor, { metric: 'open-requisitions', limit: 1 }),
    ).rejects.toMatchObject({ code: 'NATIVE_TALENT_READ_UNAVAILABLE', status: 503 });

    delete process.env[ENV];
    nativeRequest.mockReset();
    await expect(
      nativeTalentEvidenceSearch(actor, { metric: 'open-requisitions', limit: 1 }),
    ).rejects.toMatchObject({ code: 'NATIVE_TALENT_READ_UNAVAILABLE', status: 503 });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('keeps zero talent transport barrel imports in both runtime callers', async () => {
    const read = (path: string) => readFile(new URL(`../../../${path}`, import.meta.url), 'utf8');
    const evidence = await read('platform/runtime/server/src/adapters/executive/talent-evidence.ts');
    const metrics = await read('platform/runtime/server/src/adapters/executive/metrics.ts');
    for (const text of [evidence, metrics]) {
      expect(text).not.toContain('@erpx/talent-server/public/executive-evidence-sources');
      expect(text).not.toContain('@erpx/talent-server/public/executive-metric-projections');
      expect(text).not.toContain('executiveEvidenceSources');
      expect(text).not.toContain('owner26');
      expect(text).not.toMatch(/from\s+["'][^"']*native-talent-exec["']/);
      expect(text).not.toMatch(/from\s+["'][^"']*native-talent-read["']/);
      expect(text).not.toContain('nativeTalentPlan');
    }
    // Native execution surface: same mounted routes, env and fail-closed code
    // as the retired talent transports.
    expect(evidence).toContain('/talent/executive-evidence/');
    expect(evidence).toContain('ERPX_NATIVE_TALENT_READ_CONFIG');
    expect(evidence).toContain('NATIVE_TALENT_READ_UNAVAILABLE');
    expect(evidence).toContain('nativeTalentEvidenceSearch');
    expect(metrics).toContain('/talent/executive-metrics/');
    expect(metrics).toContain('ERPX_NATIVE_TALENT_READ_CONFIG');
    expect(metrics).toContain('NATIVE_TALENT_READ_UNAVAILABLE');
    expect(metrics).toContain('readTalentExecutiveMetricProjection');
    expect(metrics).toContain("'talent': readTalentExecutiveMetricProjection");
    expect(metrics).toContain('open-requisitions');
    expect(metrics).toContain('application-stage-counts');
    expect(metrics).toContain('METRIC_UNSUPPORTED');
    expect(metrics).toContain('METRIC_SOURCE_UNAVAILABLE');
    expect(metrics).toContain('nativeMetricSources');
    // The history gate is not a stamped transport file (native-metric-gate
    // stays for the catalogue caller); the drilldown recheck is retained.
    expect(metrics).toContain('talentMetricHistoryAccessFromNative');
  });
});
