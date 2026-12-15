import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
const list = vi.fn();
const status = vi.fn();
const mapped = vi.fn();
vi.mock('server-only', () => ({}));
vi.mock('@erpx/work-projection-ui/lib/destination-links', () => ({
  canonicalDestinationLinks: (value: unknown) => value,
}));
vi.mock('@erpx/files-server/public/attachments/feature', () => ({
  attachmentsV2ReadOnly: () => false,
}));
vi.mock('@erpx/files-server/public/native-attachments', () => ({
  nativeAttachmentReadAvailable: () => process.env.ERPX_NATIVE_ATTACHMENT_READ_CONFIG !== undefined,
  nativeAttachmentReadConfiguration: (raw: string) => JSON.parse(raw),
  createNativeAttachmentReadClient: () => ({ list, status }),
  nativeAttachmentReadFailure: (error: unknown) => mapped(error),
}));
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
// Sensitive-policy Talent cutover (cutover.files.talent-sensitive-policy):
// stubbed command-plan planner + native-plan executors + assertion writer.
const spHttp = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: spHttp.nativeRequest }));
const spExec = vi.hoisted(() => ({
  firstCalls: [] as Array<{ db: unknown; statement: { sql: string; values: unknown[] } }>,
  runCalls: [] as Array<{ db: unknown; statement: { sql: string; values: unknown[] } }>,
  readRow: null as Record<string, unknown> | null,
  result: { results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } },
}));
vi.mock('@erpx/platform-runtime-server/public/native-plan', () => ({
  nativeStatement: (_db: unknown, plan: { sql: string; values: unknown[] }) => plan,
  executeNativeFirst: async (db: unknown, statement: { sql: string; values: unknown[] }) => {
    spExec.firstCalls.push({ db, statement });
    return spExec.readRow;
  },
  executeNativeAll: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
  executeNativeRun: async (db: unknown, statement: { sql: string; values: unknown[] }) => {
    spExec.runCalls.push({ db, statement });
    return spExec.result;
  },
  executeNativeQuery: async () => null,
  executeNativePlan: async () => spExec.result,
  executeNativeBatch: async () => [],
}));
const spWorkflow = vi.hoisted(() => {
  const calls: Array<{ db: unknown; id: string; step: string; plan: { sql: string; values: unknown[] }; context: unknown; runCalls: number }> = [];
  const result = { results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } };
  const assertionPlan = (db: unknown, id: string, step: string, plan: { sql: string; values: unknown[] }) => {
    const call = { db, id, step, plan, context: undefined as unknown, runCalls: 0 };
    calls.push(call);
    const descriptor = {
      withContext(next: unknown) { call.context = next; return descriptor; },
      async run() { call.runCalls++; return result; },
    };
    return descriptor;
  };
  return { calls, result, assertionPlan, assertion: () => assertionPlan(undefined, '', '', { sql: '', values: [] }) };
});
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertionPlan: spWorkflow.assertionPlan,
  assertion: spWorkflow.assertion,
}));
vi.mock('@erpx/platform-contracts/permissions', () => ({ hasPermission: () => true }));

import {
  nativeAttachmentReadConfigured,
  nativeAttachmentSets,
  nativeAttachmentStatus,
} from '../../../platform/workplace/src/lib/native-attachments';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import {
  authorizeSensitiveAttachmentTarget as spAuthorize,
  sensitiveAttachmentPolicies as spPolicies,
  sensitiveAttachmentRecordVersionStep as spStep,
  sensitiveAttachmentTargetVersionGuard as spGuard,
} from '../../../modules/files/server/src/adapters/attachments/sensitive-policy';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

const actor = {
  userId: 'actor',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: 'branch',
  departmentId: null,
  assignmentId: 'assignment-actor',
  role: 'owner',
  assignmentScope: 'branch',
  scope: { kind: 'branch', branchSlug: 'north' },
  warehouseAuthority: { revision: 7, assignmentVersion: 3 },
  authority: { revision: 7, assignmentVersion: 3 },
  modules: ['records'],
  iam: { permissions: ['records.read'] },
} as unknown as WorkContext;
const config = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44993',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
});
const request = () =>
  new Request('https://acme.example.com/api/v1/holdings/acme/attachment-sets?targetType=asset&targetId=asset-1', {
    headers: { host: 'acme.example.com', cookie: 'session' },
  });

beforeEach(() => {
  list.mockReset();
  status.mockReset();
  mapped.mockReset();
});
afterEach(() => {
  delete process.env.ERPX_NATIVE_ATTACHMENT_READ_CONFIG;
});

describe('native Files attachment Next cutover', () => {
  it('fails closed when no native configuration exists', async () => {
    expect(nativeAttachmentReadConfigured()).toBe(false);
    await expect(nativeAttachmentSets(request(), actor, new URLSearchParams())).rejects.toMatchObject({ status: 503, code: 'NATIVE_ATTACHMENT_READER_UNAVAILABLE' });
    await expect(nativeAttachmentStatus(request(), actor, 'link-1')).rejects.toMatchObject({ status: 503, code: 'NATIVE_ATTACHMENT_READER_UNAVAILABLE' });
    expect(list).not.toHaveBeenCalled();
    expect(status).not.toHaveBeenCalled();
  });

  it('forwards the exact selected target and branch scope through the native reader', async () => {
    process.env.ERPX_NATIVE_ATTACHMENT_READ_CONFIG = config;
    list.mockResolvedValue([{ id: 'set-1' }]);
    status.mockResolvedValue({ linkId: 'link-1' });
    const sets = await nativeAttachmentSets(
      request(),
      actor,
      new URLSearchParams({ targetType: 'asset', targetId: 'asset-1', purposeKey: 'manual' }),
    );
    expect(sets?.status).toBe(200);
    expect(await sets?.json()).toEqual({ data: [{ id: 'set-1' }] });
    expect(list).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({
        userId: 'actor',
        holdingSlug: 'acme',
        scope: { kind: 'branch', branchSlug: 'north' },
        authority: { revision: 7, assignmentVersion: 3 },
      }),
      expect.objectContaining({
        holdingSlug: 'acme',
        targetType: 'asset',
        targetId: 'asset-1',
        purposeKey: 'manual',
        readOnly: false,
      }),
    );
    const result = await nativeAttachmentStatus(request(), actor, 'link-1');
    expect(result?.status).toBe(200);
    expect(status).toHaveBeenCalledWith(expect.anything(), expect.anything(), 'acme', 'link-1');
  });

  it('surfaces a configured native failure without falling back', async () => {
    process.env.ERPX_NATIVE_ATTACHMENT_READ_CONFIG = config;
    mapped.mockReturnValue({
      status: 409,
      code: 'ATTACHMENT_READ_CHANGED',
      message: 'The file metadata changed while it was being read.',
    });
    list.mockRejectedValue(new Error('changed'));
    await expect(
      nativeAttachmentSets(request(), actor, new URLSearchParams({ targetType: 'asset', targetId: 'asset-1' })),
    ).rejects.toMatchObject({
      status: 409,
      code: 'ATTACHMENT_READ_CHANGED',
    });
    expect(list).toHaveBeenCalledTimes(1);
    expect(mapped).toHaveBeenCalledTimes(1);
    expect(new ApiError(0, '', '')).toBeInstanceOf(Error);
  });

  it('maps an unconverted configured failure to the retained unavailable surface', async () => {
    process.env.ERPX_NATIVE_ATTACHMENT_READ_CONFIG = config;
    mapped.mockReturnValue(undefined);
    list.mockRejectedValue(new Error('socket'));
    await expect(
      nativeAttachmentSets(request(), actor, new URLSearchParams({ targetType: 'asset', targetId: 'asset-1' })),
    ).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_ATTACHMENT_READER_UNAVAILABLE',
    });
  });
});

// cutover.files.talent-sensitive-policy: sensitive-policy no longer imports
// the Talent TS transports; its six Talent kinds plan through the mounted
// native Talent command-plan router and run on the caller's unit.
const spSrc = readFileSync(
  fileURLToPath(new URL('../../../modules/files/server/src/adapters/attachments/sensitive-policy.ts', import.meta.url)),
  'utf8',
);
const spDb = { label: 'caller-unit' } as unknown as SqlDatabase;
const spActor = { userId: 'u1', companyId: 'c1' } as unknown as WorkContext;
const spBodies: unknown[] = [];
const spUrls: string[] = [];
const spSavedConfig = process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
type SpDesc = SqlStatement & { __nativeGuard?: true; __nativeWrite?: true; kind?: string; run(): Promise<unknown> };

describe('sensitive-policy Talent native cutover', () => {
  beforeEach(() => {
    spBodies.length = 0;
    spUrls.length = 0;
    spExec.firstCalls.length = 0;
    spExec.runCalls.length = 0;
    spExec.readRow = null;
    spWorkflow.calls.length = 0;
    process.env.ERPX_NATIVE_TALENT_READ_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44993',
      timeoutMs: 1_000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    });
    spHttp.nativeRequest.mockReset();
    spHttp.nativeRequest.mockImplementation(async (url: unknown, init: { body?: string }) => {
      spUrls.push(String(url));
      const body = JSON.parse(String(init.body)) as { kind: string };
      spBodies.push(body);
      return new Response(
        JSON.stringify({ data: { statements: [{ sql: `planned:${body.kind}`, values: ['v1', 'v2'] }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    });
  });
  afterEach(() => {
    if (spSavedConfig === undefined) delete process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
    else process.env.ERPX_NATIVE_TALENT_READ_CONFIG = spSavedConfig;
  });

  it('carries no Talent transport import and no authored SQL', () => {
    expect(spSrc).not.toContain('@erpx/talent-server');
    expect(spSrc).not.toContain('native-talent-read');
    expect(spSrc).not.toContain('native-talent-exec');
    expect(spSrc).not.toContain('nativeTalent');
    expect(spSrc).toContain('/talent/command-plan');
    expect(spSrc).toContain('ERPX_NATIVE_TALENT_READ_CONFIG');
    for (const kind of [
      'talent_rd_sensitive_applications', 'talent_rd_sensitive_offer',
      'talent_gd_sensitive_candidate_version', 'talent_gd_sensitive_offer_version',
      'talent_write_attachment_version_candidate', 'talent_write_attachment_version_offer',
    ]) expect(spSrc).toContain(kind);
    expect(spSrc.match(/\bSELECT\b|\bINSERT\b|\bUPDATE\b|\bDELETE\b/g) ?? []).toEqual([]);
    expect(spSrc).not.toContain('.prepare(');
    expect(spSrc).not.toContain('executeCommand');
  });

  it('plans the candidate version guard through the Talent router on the caller unit', async () => {
    const desc = spGuard(spDb, 'cmd-9', 'talent_candidate', 't1', 'c1', 3, 2) as unknown as SpDesc;
    expect(desc.__nativeGuard).toBe(true);
    expect(desc.__nativeWrite).toBe(true);
    expect(desc.kind).toBe('talent_gd_sensitive_candidate_version');
    await desc.run();
    expect(spUrls).toEqual(['http://127.0.0.1:44993/api/v1/holdings/acme/talent/command-plan']);
    expect(spBodies).toEqual([{ kind: 'talent_gd_sensitive_candidate_version', values: ['t1', 'c1', 3], guard: true }]);
    expect(spWorkflow.calls).toHaveLength(1);
    expect(spWorkflow.calls[0]).toMatchObject({
      id: 'cmd-9',
      step: 'sensitive-attachment-owner-2',
      plan: { sql: 'planned:talent_gd_sensitive_candidate_version', values: ['v1', 'v2'] },
      runCalls: 1,
    });
    expect(spWorkflow.calls[0]!.db).toBe(spDb);
  });

  it('maps the offer version guard kind', () => {
    const desc = spGuard(spDb, 'cmd-1', 'talent_offer', 't1', 'c1', 5, 0) as unknown as SpDesc;
    expect(desc.kind).toBe('talent_gd_sensitive_offer_version');
  });

  it('plans the offer attachment write through the write branch on the caller unit', async () => {
    const desc = spStep(spDb, 'talent_offer', 't1', 2, 999) as unknown as SpDesc;
    expect(desc.__nativeWrite).toBe(true);
    expect(desc.kind).toBe('talent_write_attachment_version_offer');
    await desc.run();
    expect(spBodies).toEqual([{ kind: 'talent_write_attachment_version_offer', values: [999, 't1', 2], write: true }]);
    expect(spExec.runCalls).toHaveLength(1);
    expect(spExec.runCalls[0]!.db).toBe(spDb);
    expect(spExec.runCalls[0]!.statement).toEqual({ sql: 'planned:talent_write_attachment_version_offer', values: ['v1', 'v2'] });
  });

  it('maps the candidate attachment write kind', () => {
    const desc = spStep(spDb, 'talent_candidate', 't1', 4, 999) as unknown as SpDesc;
    expect(desc.kind).toBe('talent_write_attachment_version_candidate');
  });

  it('returns no guard or step for non-Talent sensitive targets', () => {
    expect(spGuard(spDb, 'cmd-1', 'talent_application', 't1', 'c1', 1, 0)).toBeNull();
    expect(spStep(spDb, 'talent_application', 't1', 1, 999)).toBeNull();
  });

  it('reads the sensitive offer through the owner-read kind and scopes the actor', async () => {
    const policy = spPolicies.find((p) => p.targetType === 'talent_offer')!;
    spExec.readRow = { company_id: 'c1', version: 2, branch_id: null, department_id: null, owner_id: 'u1', pending_hire_delivery: 0 };
    const scope = await spAuthorize(spDb, spActor, policy, 't1', 'read');
    expect(scope).toEqual({ companyId: 'c1', branchId: null, departmentId: null, version: 2, editable: false });
    expect(spBodies).toEqual([{ kind: 'talent_rd_sensitive_offer', values: ['t1', 'c1'] }]);
    expect(spExec.firstCalls).toHaveLength(1);
    expect(spExec.firstCalls[0]!.db).toBe(spDb);
    expect(spExec.firstCalls[0]!.statement).toEqual({ sql: 'planned:talent_rd_sensitive_offer', values: ['v1', 'v2'] });
  });

  it('reads the sensitive application through the owner-read kind', async () => {
    const policy = spPolicies.find((p) => p.targetType === 'talent_candidate')!;
    spExec.readRow = { company_id: 'c1', version: 3, owner_branch_id: 'b1', owner_department_id: 'd1', is_owner: 1 };
    const scope = await spAuthorize(spDb, spActor, policy, 't1', 'read');
    expect(scope).toEqual({ companyId: 'c1', branchId: 'b1', departmentId: 'd1', version: 3, editable: false });
    expect(spBodies).toEqual([{ kind: 'talent_rd_sensitive_applications', values: ['u1', 'u1', 'u1', 't1', 'c1'] }]);
  });

  it('fails closed when the Talent native configuration is missing', async () => {
    delete process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
    const desc = spGuard(spDb, 'cmd-1', 'talent_candidate', 't1', 'c1', 1, 0) as unknown as SpDesc;
    await expect(desc.run()).rejects.toMatchObject({ status: 503, code: 'NATIVE_TALENT_READ_UNAVAILABLE' });
    const policy = spPolicies.find((p) => p.targetType === 'talent_offer')!;
    await expect(spAuthorize(spDb, spActor, policy, 't1', 'read'))
      .rejects.toMatchObject({ status: 503, code: 'NATIVE_TALENT_READ_UNAVAILABLE' });
    expect(spHttp.nativeRequest).not.toHaveBeenCalled();
  });
});
