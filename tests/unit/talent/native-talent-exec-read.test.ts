import { readFile } from 'node:fs/promises';
import { describe, expect, it, vi, afterEach } from 'vitest';

vi.mock('server-only', () => ({}));
const { nativeRequest, enforcementMode, moduleAccess } = vi.hoisted(() => ({
  nativeRequest: vi.fn(),
  enforcementMode: vi.fn(async () => 'shadow' as string),
  moduleAccess: vi.fn(() => true),
}));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
vi.mock('@erpx/commercial-server/public/purchase-command-boundary', () => ({
  talentPackageEnforcementMode: enforcementMode,
}));
vi.mock('@erpx/commercial-server/adapters/development-package-enforcement', () => ({
  talentPackageEnforcementMode: enforcementMode,
}));
vi.mock('@erpx/platform-catalogue/module-access', () => ({
  hasModuleAccess: moduleAccess,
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
import { talentMetricHistoryAccessFromNative } from '../../../modules/talent/server/src/adapters/native-metric-gate';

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
    // The history gate executes natively (r10w30): it probes the mounted
    // metric-rows route per metric instead of planning the two metric
    // reads on the caller unit; no transport plan import remains.
    expect(gate.match(/executeNativeFirst(?:<[^>]*>)?\(database,await nativeTalentPlan\("talent_rd_metric_/g) ?? []).toHaveLength(0);
    expect(gate).not.toContain('nativeTalentPlan');
    expect(gate).toContain('/talent/executive-metrics/');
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

  // retire.talent.owner-route-transports kind census (r10w02): every literal
  // kind the 13 production callers pass to the TS transports, plus the 24
  // template source-image kinds purchases.ts builds from its 6 targets, is
  // registered in the Rust read/guard/write registries, so last-caller
  // cutover deletes only the TS bridge — no Rust kind can go missing.
  it('pins every caller kind against the Rust registries', async () => {
    const read = (path: string) =>
      readFile(new URL(`../../../${path}`, import.meta.url), 'utf8');
    const rust = [
      await read('modules/talent/server/src/adapters/native_talent_read_sql.rs'),
      await read('modules/talent/server/src/adapters/native_talent_write_sql.rs'),
      await read('modules/talent/server/src/adapters/native_talent_evidence/exec.rs'),
    ].join('\n');
    const literalKinds = [
      'talent_gd_file_authority', 'talent_gd_handoff_source_image', 'talent_gd_hire_not_consumed',
      'talent_gd_hire_source', 'talent_gd_sensitive_candidate_version', 'talent_gd_sensitive_offer_version',
      'talent_rd_assignment_share_lock', 'talent_rd_assignment_version', 'talent_rd_attachment_read_candidate',
      'talent_rd_attachment_read_offer', 'talent_rd_attachment_source_locks', 'talent_rd_command_receipt',
      'talent_rd_consume_hire_candidate_lock', 'talent_rd_consume_hire_handoff_receipt',
      'talent_rd_handoff_source_image', 'talent_rd_hire_handoff_queue', 'talent_rd_hire_source_row',
      'talent_rd_metric_authority', 'talent_rd_metric_history', 'talent_rd_owner_source_locks',
      'talent_rd_package_obligation_facts', 'talent_rd_package_obligation_locks',
      'talent_rd_product_candidate_privacy', 'talent_rd_product_hire_entry', 'talent_rd_scope_legal_destroy',
      'talent_rd_scope_legal_hold', 'talent_rd_scope_legal_hold_release', 'talent_rd_scope_people_manage',
      'talent_rd_scope_records_read', 'talent_rd_scope_records_review', 'talent_rd_scope_records_write',
      'talent_rd_scope_talent_documents_manage', 'talent_rd_scope_talent_documents_read',
      'talent_rd_sensitive_applications', 'talent_rd_sensitive_offer',
      'talent_rd_workforce_actor_scope_authority', 'talent_rd_workforce_actor_scope_authority_hr',
      'talent_rd_workforce_actor_scope_base', 'talent_rd_workforce_actor_scope_hr',
      'talent_write_attachment_version_candidate', 'talent_write_attachment_version_offer',
      'talent_write_hire_consumption_receipt',
    ];
    const templateKinds = ['requisition', 'candidate', 'application', 'proposal', 'offer', 'handoff']
      .flatMap((target) => ['rd', 'gd'].flatMap((side) =>
        ['source_image', 'source_image_file'].map((suffix) => `talent_${side}_${target}_${suffix}`)));
    for (const kind of [...literalKinds, ...templateKinds]) expect(rust, kind).toContain(kind);
    const domain = await read('modules/talent/server/src/domain/native_talent_evidence.rs');
    expect(domain).toContain('"open-requisitions"');
    expect(domain).toContain('"application-stage-counts"');
    expect(await read('platform/composition/src/private_development_api.rs'))
      .toContain('talent_requisition_http_router(');
  });
});

// cutover.talent.transport-callers-internal (r10w30): the history gate now
// executes on the mounted metric-rows route (native execution) instead of
// planning the two metric reads on the caller unit. Non-enforced modes and
// failed session facts keep the retired short-circuits (no owner call);
// in enforced mode each metric verdict is its route outcome, with a gate
// refusal mapping to false for that metric only.
describe('talent metric gate native execution (r10w30)', () => {
  const denied = () =>
    new Response(
      JSON.stringify({
        error: {
          code: 'METRIC_SOURCE_UNAVAILABLE',
          message: 'Recruitment history and current reviewer authority are required.',
        },
      }),
      { status: 403, headers: { 'content-type': 'application/json' } },
    );

  it('admits both metrics in non-enforced mode without contacting the owner', async () => {
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('shadow');
    moduleAccess.mockReset();
    moduleAccess.mockReturnValue(true);
    nativeRequest.mockReset();
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).resolves.toEqual({
      'open-requisitions': true,
      'application-stage-counts': true,
    });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('admits neither metric when the session facts fail, without contacting the owner', async () => {
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('enforced');
    moduleAccess.mockReset();
    moduleAccess.mockReturnValue(false);
    nativeRequest.mockReset();
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).resolves.toEqual({
      'open-requisitions': false,
      'application-stage-counts': false,
    });
    expect(nativeRequest).not.toHaveBeenCalled();

    moduleAccess.mockReturnValue(true);
    const reviewerless = { ...actor, iam: { permissions: ['records.read'] } } as never;
    await expect(talentMetricHistoryAccessFromNative({} as never, reviewerless)).resolves.toEqual({
      'open-requisitions': false,
      'application-stage-counts': false,
    });
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it('probes both mounted metric routes with the exec gate headers in enforced mode', async () => {
    process.env[ENV] = config;
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('enforced');
    moduleAccess.mockReset();
    moduleAccess.mockReturnValue(true);
    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () => ok({ rows: [{ label: 'Engineer', value: '2' }] }));
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).resolves.toEqual({
      'open-requisitions': true,
      'application-stage-counts': true,
    });
    expect(nativeRequest).toHaveBeenCalledTimes(2);
    expect(String(nativeRequest.mock.calls[0]![0])).toContain(
      '/api/v1/holdings/acme/talent/executive-metrics/open-requisitions',
    );
    expect(String(nativeRequest.mock.calls[1]![0])).toContain(
      '/api/v1/holdings/acme/talent/executive-metrics/application-stage-counts',
    );
    const init = nativeRequest.mock.calls[0]![1] as { method: string; headers: Record<string, string> };
    expect(init.method).toBe('POST');
    expect(init.headers).toMatchObject({
      host: 'acme.example.com',
      'x-erpx-context-company': 'company-1',
      'x-erpx-context-actor': 'user-1',
      'x-erpx-context-assignment': 'assignment-1',
      'x-erpx-context-role': 'role-1',
      'x-erpx-context-branch': 'branch-1',
      'x-erpx-talent-enforcement': 'enforced',
      'x-erpx-talent-module': '1',
      'x-erpx-records-read': '1',
      'x-erpx-records-review': '1',
    });
    expect(init.headers).not.toHaveProperty('x-erpx-context-department');
    expect(JSON.parse((nativeRequest.mock.calls[0]![1] as { body: string }).body)).toEqual({
      breakdown: 'default',
    });
    expect(JSON.parse((nativeRequest.mock.calls[1]![1] as { body: string }).body)).toEqual({
      breakdown: 'default',
      from: 0,
      toExclusive: 1,
    });
    expect(nativeRequest.mock.calls[0]![2]).toBe(1000);
  });

  it('maps a per-metric gate refusal to false for that metric only', async () => {
    process.env[ENV] = config;
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('enforced');
    moduleAccess.mockReset();
    moduleAccess.mockReturnValue(true);
    nativeRequest
      .mockReset()
      .mockImplementationOnce(async () => denied())
      .mockImplementationOnce(async () => ok({ rows: [] }));
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).resolves.toEqual({
      'open-requisitions': false,
      'application-stage-counts': true,
    });

    nativeRequest
      .mockReset()
      .mockImplementationOnce(async () => ok({ rows: [] }))
      .mockImplementationOnce(async () => denied());
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).resolves.toEqual({
      'open-requisitions': true,
      'application-stage-counts': false,
    });

    nativeRequest.mockReset().mockImplementation(async () => denied());
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).resolves.toEqual({
      'open-requisitions': false,
      'application-stage-counts': false,
    });
  });

  it('fails closed unconfigured or on transport failure in enforced mode', async () => {
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('enforced');
    moduleAccess.mockReset();
    moduleAccess.mockReturnValue(true);
    delete process.env[ENV];
    nativeRequest.mockReset();
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).rejects.toMatchObject({
      code: 'NATIVE_TALENT_READ_UNAVAILABLE',
      status: 503,
    });
    expect(nativeRequest).not.toHaveBeenCalled();

    process.env[ENV] = config;
    nativeRequest.mockImplementation(async () => {
      throw new Error('connect refused');
    });
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).rejects.toMatchObject({
      code: 'NATIVE_TALENT_READ_UNAVAILABLE',
      status: 503,
    });
  });

  it('forwards non-gate owner errors unchanged', async () => {
    process.env[ENV] = config;
    enforcementMode.mockReset();
    enforcementMode.mockResolvedValue('enforced');
    moduleAccess.mockReset();
    moduleAccess.mockReturnValue(true);
    nativeRequest.mockReset();
    nativeRequest.mockImplementation(async () =>
      new Response(
        JSON.stringify({ error: { code: 'TALENT_EVIDENCE_INVALID', message: 'Use a bounded Talent executive-evidence read.' } }),
        { status: 422, headers: { 'content-type': 'application/json' } },
      ));
    await expect(talentMetricHistoryAccessFromNative({} as never, actor)).rejects.toMatchObject({
      code: 'TALENT_EVIDENCE_INVALID',
      status: 422,
    });
  });
});

// migrate.talent.owner-read-route (r10w36, W1): the standalone Rust
// owner-read route executes the allow-listed read kinds on one owner
// unit and returns {data:{rows}}. Lock statements, deferred witness
// guards and every non-W1 image stay caller-unit planned statements:
// they must remain registered in the read/guard registries but absent
// from the route allow-list, so a separate-connection read can never
// silently replace caller-transaction semantics.
describe('talent owner-read route allow-list (r10w36)', () => {
  const allowed = [
    'talent_rd_product_hire_entry',
    'talent_rd_product_candidate_privacy',
    'talent_rd_assignment_version',
    'talent_rd_candidate_source_image_file',
    'talent_rd_offer_source_image_file',
    'talent_rd_scope_records_read',
    'talent_rd_scope_records_review',
    'talent_rd_scope_records_write',
    'talent_rd_scope_talent_documents_read',
    'talent_rd_scope_talent_documents_manage',
    'talent_rd_scope_people_manage',
    'talent_rd_scope_legal_hold',
    'talent_rd_scope_legal_hold_release',
    'talent_rd_scope_legal_destroy',
  ];
  const excluded = [
    'talent_rd_owner_source_locks',
    'talent_rd_attachment_source_locks',
    'talent_rd_package_obligation_locks',
    'talent_rd_package_obligation_facts',
    'talent_rd_assignment_share_lock',
    'talent_gd_file_authority',
    'talent_gd_candidate_source_image_file',
    'talent_gd_offer_source_image_file',
    'talent_rd_candidate_source_image',
    'talent_rd_offer_source_image',
    'talent_rd_requisition_source_image_file',
    'talent_rd_handoff_source_image_file',
    'talent_rd_metric_authority',
    'talent_rd_workspace_record_read',
  ];

  it('executes exactly the W1 kinds from the registry on one owner unit', async () => {
    const read = (path: string) =>
      readFile(new URL(`../../../${path}`, import.meta.url), 'utf8');
    const domain = await read('modules/talent/server/src/domain/native_talent_owner_read.rs');
    const exec = await read('modules/talent/server/src/adapters/native_talent_owner_read/exec.rs');
    const http = await read('modules/talent/server/src/adapters/native_talent_owner_read/http.rs');
    const registry = await read('modules/talent/server/src/adapters/native_talent_read_sql.rs');
    const surface = await read('modules/talent/server/src/public/native_talent_owner_read.rs');

    expect(http).toContain('/api/v1/holdings/{holding_slug}/talent/owner-read');
    expect(http).toContain('"data": {"rows": rows}');
    expect(http).toContain('.route(');
    expect(domain).toContain('TALENT_OWNER_READ_INVALID');
    expect(domain).toContain('NATIVE_TALENT_OWNER_READ_UNAVAILABLE');
    // One PgUnitOfWork transaction per request on the pool; the same
    // executor also runs on a caller's already-open connection.
    expect(exec).toContain('PgUnitOfWork::new(self.pool.clone())');
    expect(exec).toContain('TransactionOptions::default()');
    expect(exec).toContain('pub async fn execute_on_connection(');
    expect(exec).toContain('read_statement(kind)');
    expect(exec).toContain('row_to_json(x)::text AS row_json');

    const allowlist = domain.slice(domain.indexOf('OWNER_READ_KINDS'));
    const listed = allowlist.slice(0, allowlist.indexOf('];'));
    for (const kind of allowed) {
      expect(listed, kind).toContain(`"${kind}"`);
      expect(registry, kind).toContain(`"${kind}"`);
    }
    for (const kind of excluded) {
      expect(listed, kind).not.toContain(`"${kind}"`);
      // Excluded kinds stay registered for caller-unit planning (W2/W4).
      expect(registry, kind).toContain(kind);
    }
    expect(surface).toContain('router_for_holdings');
    expect(surface).toContain('TalentOwnerReadTarget');
    expect(surface).toContain('execute_on_connection');
    expect(surface).toContain('OWNER_READ_KINDS');
  });
});

// cutover.talent.transport-callers-internal (r10w40, C1 adoption): the
// purchase surface adopts the commercial primed boundary client and the
// W1 owner-read route for authority + candidate/offer file witnesses.
// Deferred talent guards and owner locks stay caller-unit planned
// statements (transport deletion stays blocked on them plus rows 5/9/10/11).
describe('talent purchase adoption pins (r10w40)', () => {
  it('pins primed-boundary and owner-read adoption in purchases + attachment-purchases', async () => {
    const read = (name: string) =>
      readFile(new URL(`../../../modules/talent/server/src/adapters/${name}`, import.meta.url), 'utf8');
    const purchases = await read('purchases.ts');
    const attachments = await read('attachment-purchases.ts');
    for (const text of [purchases, attachments]) {
      expect(text).not.toContain('purchase-command-boundary');
      expect(text).toContain('@erpx/commercial-server/public/purchase-boundary-client');
    }
    expect(purchases).toContain('/talent/owner-read');
    expect(purchases).toContain('talent_rd_scope_talent_documents_read');
    expect(purchases).toContain('talent_rd_owner_source_locks');
    expect(attachments).toContain('primePurchaseBoundary');
    expect(attachments).not.toContain('purchaseCommandBoundary(');
    expect(attachments).toContain('talent_rd_assignment_share_lock');
    expect(attachments).toContain('talent_gd_file_authority');
  });
});

// cutover.talent.transport-callers-internal (r10w129, row 9 adoption): the
// product-entry witnesses execute on the mounted W1 owner-read route when
// the caller presents holding identity (beginTalentProductSourceRead always
// does); holding-unknown legacy scopes keep the caller-unit planned read on
// their holding-scoped database. Rows 5 (W3) and 10-11 (W4) stay blocked.
describe('talent product-entry owner-read adoption pins (r10w129)', () => {
  it('pins owner-read adoption plus the retained planned fallback in product-entry', async () => {
    const entry = await readFile(new URL('../../../modules/talent/server/src/adapters/product-entry.ts', import.meta.url), 'utf8');
    expect(entry).not.toContain('purchase-command-boundary');
    expect(entry).toContain('/talent/owner-read');
    expect(entry).toContain('ownerFirst(scope,"talent_rd_product_hire_entry"');
    expect(entry).toContain('ownerFirst(scope,"talent_rd_product_candidate_privacy"');
    expect(entry).toContain('ownerFirst<{version:number}>(actor,"talent_rd_assignment_version"');
    expect(entry).toContain('holdingSlug:actor.holdingSlug,holdingId:actor.holdingId');
    expect(entry).toContain('export type TalentProductEntryScope=');
    // Holding-unknown scopes keep the exact caller-unit planned reads.
    expect(entry).toContain('executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_hire_entry",[scope.companyId,id,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]))');
    expect(entry).toContain('executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_candidate_privacy",[scope.companyId,id,...permissions.flatMap(()=>[scope.assignmentId,scope.userId,scope.role]),scope.assignmentId,scope.assignmentVersion]))');
    expect(entry).not.toContain('database.prepare(');
  });
});
