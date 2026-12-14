import { readFile } from 'node:fs/promises';
import { describe, expect, it, vi, afterEach } from 'vitest';

vi.mock('server-only', () => ({}));
const { nativeRequest, enforcementMode } = vi.hoisted(() => ({
  nativeRequest: vi.fn(),
  enforcementMode: vi.fn(async () => 'shadow' as string),
}));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
vi.mock('@erpx/commercial-server/public/purchase-command-boundary', () => ({
  talentPackageEnforcementMode: enforcementMode,
}));
vi.mock('@erpx/commercial-server/adapters/development-package-enforcement', () => ({
  talentPackageEnforcementMode: enforcementMode,
}));
vi.mock('@erpx/platform-catalogue/module-access', () => ({
  hasModuleAccess: () => true,
}));
vi.mock('@erpx/identity-access-ui/lib/permissions', () => ({
  hasPermission: (_actor: unknown, permission: string) =>
    permission === 'records.read' || permission === 'records.review',
}));

import {
  nativeTalentEvidenceSearch,
  nativeTalentMetricRows,
} from '../../../modules/talent/server/src/adapters/native-talent-exec';
import { executiveEvidenceSources } from '../../../modules/talent/server/src/adapters/executive-evidence-sources';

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

describe('talent lane 892 exec evidence/metric native cutover', () => {
  it('posts semantic search facts to the mounted evidence route with gate headers', async () => {
    process.env[ENV] = config;
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('shadow');
    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () => ok({ rows: [{ id: 'req-1', job_title: 'Engineer' }] }));
    const sources = executiveEvidenceSources({} as never);
    const rows = await sources.searchRows0(
      actor,
      {
        metric: 'open-requisitions',
        filters: { from: '2026-01-01', to: '2026-01-02' },
        query: 'eng',
        limit: 2,
      } as never,
      { jobTitle: 'Engineer', id: 'req-0' } as never,
    );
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

  it('returns metric rows with the retired plan kind and bind tuple forwarded', async () => {
    process.env[ENV] = config;
    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () =>
      ok({
        rows: [{ label: 'Engineer', value: '2' }],
        kind: 'talent_rd_exec_metric_open_requisitions_open_default',
        values: ['company-1', 'branch-1', 'branch-1', null, null],
      }),
    );
    await expect(
      nativeTalentMetricRows(actor, { metric: 'open-requisitions', breakdown: 'default' }),
    ).resolves.toEqual({
      rows: [{ label: 'Engineer', value: '2' }],
      kind: 'talent_rd_exec_metric_open_requisitions_open_default',
      values: ['company-1', 'branch-1', 'branch-1', null, null],
    });
    expect(String(nativeRequest.mock.calls[0]![0])).toContain(
      '/api/v1/holdings/acme/talent/executive-metrics/open-requisitions',
    );
    expect(JSON.parse((nativeRequest.mock.calls[0]![1] as { body: string }).body)).toEqual({
      breakdown: 'default',
    });
  });

  it('forwards the enforced gate denial code and fails closed unconfigured', async () => {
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

    delete process.env[ENV];
    nativeRequest.mockReset();
    await expect(
      nativeTalentEvidenceSearch(actor, { metric: 'open-requisitions', limit: 1 }),
    ).rejects.toMatchObject({ code: 'NATIVE_TALENT_READ_UNAVAILABLE', status: 503 });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('keeps every exec statement byte-identical to the registry plan modulo bind markers', async () => {
    const registry = await readFile(
      new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url),
      'utf8',
    );
    const domain = await readFile(
      new URL('../../../modules/talent/server/src/domain/native_talent_exec.rs', import.meta.url),
      'utf8',
    );
    const registrySql = new Map<string, string>();
    for (const match of registry.matchAll(/const (SQL_(?:RD_EXEC_[A-Z_]+|RD_METRIC_AUTHORITY|RD_METRIC_HISTORY)): &str =\s*(r#".*?"#|"(?:\\.|[^"\\])*");/gs)) {
      const literal = match[2]!;
      registrySql.set(
        match[1]!.slice(4),
        literal.startsWith('r#"') ? literal.slice(3, -2) : (JSON.parse(literal) as string),
      );
    }
    const domainSql = new Map<string, string>();
    for (const match of domain.matchAll(/pub const ((?:RD_EXEC_[A-Z_]+|RD_METRIC_AUTHORITY|RD_METRIC_HISTORY)_SQL): &str = r#"(.*?)"#;/gs)) {
      domainSql.set(match[1]!.slice(0, -4), match[2]!);
    }
    expect(domainSql.size).toBe(32);
    for (const [name, sql] of registrySql) {
      if (!name.startsWith('RD_EXEC') && !name.startsWith('RD_METRIC')) continue;
      expect(domainSql.get(name), name).toBeDefined();
      expect(domainSql.get(name)!.replace(/\$\d+/g, '?'), name).toBe(sql);
    }
  });

  it('retires plan kinds and the source gate from every exec consumer', async () => {
    const read = (name: string) =>
      readFile(new URL(`../../../modules/talent/server/src/adapters/${name}`, import.meta.url), 'utf8');
    const evidence = await read('executive-evidence-sources.ts');
    const projections = await read('executive-metric-projections.ts');
    const gate = await read('native-metric-gate.ts');
    const transport = await read('native-talent-exec.ts');
    for (const text of [evidence, projections, gate]) {
      expect(text).not.toContain('talent_rd_exec_');
      expect(text).not.toContain('nativeTalentReadAll');
      expect(text).not.toContain('talentMetricSourceFromNative');
    }
    for (const text of [evidence, projections]) expect(text).not.toContain('nativeTalentPlan');
    // The history gate keeps only its two metric planned reads, executed
    // directly on the caller unit (R8W632 caller-unit conversion).
    expect(gate.match(/executeNativeFirst(?:<[^>]*>)?\(database,await nativeTalentPlan\("talent_rd_metric_/g) ?? []).toHaveLength(2);
    expect(gate).not.toContain('nativeTalentReadFirst');
    expect(evidence).toContain('nativeTalentEvidenceSearch');
    expect(projections).toContain('nativeTalentMetricRows');
    expect(projections).toContain('METRIC_UNSUPPORTED');
    expect(projections).toContain('METRIC_SOURCE_UNAVAILABLE');
    expect(gate).toContain('talentMetricHistoryAccessFromNative');
    // The detail page is transport only (retire.talent.detail-page-composition):
    // owners, the receipt check, canWrite and purchases come from the native
    // 12-field payload; no planned reads or direct execution remain here.
    const detail = await readFile(
      new URL('../../../modules/talent/server/src/public/native-talent-detail-page.ts', import.meta.url),
      'utf8',
    );
    expect(detail).not.toContain('nativeTalentReadAll');
    expect(detail).not.toContain('nativeTalentReadFirst');
    expect(detail.match(/nativeTalentPlan/g) ?? []).toHaveLength(0);
    expect(detail.match(/executeNativeAll/g) ?? []).toHaveLength(0);
    expect(detail.match(/executeNativeFirst/g) ?? []).toHaveLength(0);
    expect(detail.match(/talentPurchaseControls/g) ?? []).toHaveLength(0);
    expect(transport).toContain('/talent/executive-evidence/');
    expect(transport).toContain('/talent/executive-metrics/');
  });

  // retire.talent.owner-route-transports census guard (W108): the 7 stamped
  // transport files (491 lines) emit no SQL and keep no TS fallback; the
  // mounted axum owner plans (command-plan) and executes (evidence/metric
  // routes, mounted in native_lane_mounts.rs). All 7 stay caller-held by 13
  // production callers outside this stamp (files sensitive-policy,
  // people-payroll hire handoffs x3, talent internal x7, platform-runtime
  // talent-evidence + metrics), so this guard fails first at last-caller
  // cutover, when the files, barrels and this pin are deleted together.
  it('pins the owner-route transport family census, fail-closed config and Rust parity', async () => {
    const read = (path: string) =>
      readFile(new URL(`../../../${path}`, import.meta.url), 'utf8');
    const stamped = [
      'modules/talent/server/src/adapters/native-talent-read.ts',
      'modules/talent/server/src/adapters/native-talent-exec.ts',
      'modules/talent/server/src/adapters/executive-evidence-sources.ts',
      'modules/talent/server/src/adapters/executive-metric-projections.ts',
      'modules/talent/server/src/public/native-talent-read.ts',
      'modules/talent/server/src/public/executive-evidence-sources.ts',
      'modules/talent/server/src/public/executive-metric-projections.ts',
    ];
    for (const path of stamped) {
      const text = await read(path);
      expect(text.match(/\bSELECT\b|\bINSERT\b|\bUPDATE\b|\bDELETE\b/g) ?? [], path).toEqual([]);
      for (const word of ['SELECT', 'INSERT', 'UPDATE', 'DELETE'])
        expect(text.includes(word), `${path}:${word}`).toBe(false);
      expect(text, path).not.toContain('executeCommand');
      expect(text, path).not.toContain('.prepare(');
    }
    const bridge = await read(stamped[0]!);
    expect(bridge.match(/export (?:async )?function nativeTalent\w+/g) ?? []).toHaveLength(6);
    expect(bridge).toContain("new ApiError(503, 'NATIVE_TALENT_READ_UNAVAILABLE'");
    expect(bridge).toContain('ERPX_NATIVE_TALENT_READ_CONFIG');
    expect(bridge).toContain('new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080])');
    expect(bridge).toContain('/talent/command-plan');
    expect(bridge).toContain('statements.length !== 1');
    expect(bridge).toContain('entry.values.length > 64');
    expect(bridge).toContain('{ kind, values, write: true }');
    expect(bridge).toContain('{ kind, values, guard: true }');
    const transport = await read(stamped[1]!);
    expect(transport.match(/export async function nativeTalent\w+/g) ?? []).toHaveLength(2);
    expect(transport).toContain('talentPackageEnforcementMode()');
    expect(transport).toContain("'x-erpx-talent-enforcement': mode");
    expect(transport).toContain("'x-erpx-talent-module'");
    expect(transport).toContain("'x-erpx-records-read'");
    expect(transport).toContain("'x-erpx-records-review'");
    expect(transport).toContain('response.status');
    expect(transport).toContain("'NATIVE_TALENT_READ_UNAVAILABLE'");
    expect(transport).not.toContain('nativeTalentPlan');
    expect(await read('modules/talent/server/src/adapters/requisition_http.rs'))
      .toContain('/api/v1/holdings/{holding_slug}/talent/command-plan');
    const evidenceRust = await read('modules/talent/server/src/adapters/native_talent_evidence/http.rs');
    expect(evidenceRust).toContain('/api/v1/holdings/{holding_slug}/talent/executive-evidence/{metric}/search');
    expect(evidenceRust).toContain('/api/v1/holdings/{holding_slug}/talent/executive-metrics/{metric}');
    expect(await read('platform/composition/src/native_lane_mounts.rs'))
      .toContain('native_talent_evidence::router_for_holdings');
    expect(await read(stamped[4]!)).toContain("from '../adapters/native-talent-read'");
  });
});
