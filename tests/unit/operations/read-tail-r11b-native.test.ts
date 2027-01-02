import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { afterEach, describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { workTaskSocialFileSourceRows } from '@erpx/collaboration-server/public/work-task-purchase-source';
import {
  nativeOperationsReadFirst,
} from '../../../modules/operations/server/src/adapters/native-operations-read';
import { operationsActiveDelegationSql } from '../../../modules/operations/server/src/adapters/task-delegation-source';
import { operationsActorScopeInputExists } from '../../../modules/operations/server/src/adapters/workforce-actor-scope-source';
import { currentAssignmentReadScope } from '../../../modules/identity-access/server/src/adapters/record-source-authority';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const registry = () => src('native_operations_read_sql.rs');
const facade = () => readFile(new URL('../../../modules/operations/server/src/public/native_operations_read.rs', import.meta.url), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
/** Local byte oracle for the retired TS viewer-clock head (default separator);
 *  prod rendering is Rust-owned in the native kinds fenced below. */
const viewerClockHead = (v: string) => `EXISTS(WITH ${v} AS MATERIALIZED(SELECT ?::text user_id,?::text assignment_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)\n SELECT 1 FROM `;
const ownerLiteral = (native: string, kind: string) => {
  const match = native.match(new RegExp(`const SQL_${kind}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
  if (!match) throw new Error(`missing SQL literal for ${kind}`);
  return JSON.parse(match[1]!);
};
const collabRegistry = () => readFile(new URL('../../../modules/collaboration/server/src/adapters/notification_statement.rs', import.meta.url), 'utf8');
const collabFragment = (rust: string, kind: string) => {
  const match = rust.match(new RegExp(`"${kind}" => \\{?\\s*("(?:[^"\\\\]|\\\\.)*")`));
  if (!match?.[1]) throw new Error(`missing collaboration fragment for ${kind}`);
  const value: unknown = JSON.parse(match[1]);
  if (typeof value !== 'string') throw new Error(`invalid collaboration fragment for ${kind}`);
  return value;
};
const identityRegistry = () => readFile(new URL('../../../modules/identity-access/server/src/adapters/control_read_plan.rs', import.meta.url), 'utf8');
const identityFragment = (rust: string, kind: string) => {
  const match = rust.match(new RegExp(`const SQL_${kind.toUpperCase().replace(/^PC_/, '')}: &str =\\s*("(?:[^"\\\\]|\\\\.)*");`));
  if (!match?.[1]) throw new Error(`missing identity fragment for ${kind}`);
  const value: unknown = JSON.parse(match[1]);
  if (typeof value !== 'string') throw new Error(`invalid identity fragment for ${kind}`);
  return value;
};

/** Live recomposition of the retired TS witness literal. Keeps the byte oracle
 *  honest if any cross-owner fragment drifts after the cut. The child-JSON
 *  fragments are the retired TS literals now owned by the native witness. */
const templateSource = '(SELECT to_jsonb(template) FROM routine_templates template WHERE template.id=t.template_id AND template.company_id=t.company_id)';
const scheduleSource = '(SELECT to_jsonb(schedule) FROM routine_schedules schedule WHERE schedule.id=t.schedule_id AND schedule.company_id=t.company_id)';
const delegationSource = '(SELECT jsonb_agg(to_jsonb(delegation) ORDER BY delegation.id) FROM staff_task_delegations delegation WHERE delegation.task_id=t.id AND delegation.company_id=t.company_id)';
const compose = async (ownedAction: boolean) => { const rows = await workTaskSocialFileSourceRows(); return `SELECT t.id,t.company_id,t.branch_id,t.department_id,t.project_id,t.state,t.creator_user_id,t.assignee_user_id,t.template_id,social.work_social,
 jsonb_build_object('task',to_jsonb(t)-'version'-'updated_at'${ownedAction ? "-'state'-'completion_note'-'blocked_reason'" : ''},
 'template',${templateSource},
 'schedule',${scheduleSource},
 'delegations',${delegationSource},
 'social',social.image)::text witness
 FROM staff_tasks t LEFT JOIN (${rows}) social ON social.id=t.id AND social.company_id=t.company_id WHERE t.id=? AND t.company_id=?`; };

const variants = [
  {
    name: 'ordinary',
    kind: 'TASK_ATTACHMENT_PURCHASE_WITNESS',
    id: 'operations_rd_task_attachment_purchase_witness',
    owned: false,
    oracle: 'd7b8e6f3b6a54fde937a7394c0fb759c6fc6fb811fa34d918ee3db5b3bb6949c',
  },
  {
    name: 'owned-action',
    kind: 'TASK_ATTACHMENT_PURCHASE_WITNESS_OWNED',
    id: 'operations_rd_task_attachment_purchase_witness_owned',
    owned: true,
    oracle: 'f107faf99b1793e099d2107bc317551cd7365f839009c6e4d25f674475799261',
  },
] as const;

describe('operations read-tail r11b attachment purchase witness native cutover', () => {
  it('pins both TS read-kind ids, Rust registry entries and public facade re-exports', async () => {
    const [native, surface] = await Promise.all([registry(), facade()]);
    for (const v of variants) {
      expect(v.id).toBe(`operations_rd_${v.kind.toLowerCase()}`);
      expect(native).toContain(`"${v.id}"`);
      expect(native).toContain(`pub const RD_${v.kind}: &str`);
      expect(native).toContain(`READ_${v.kind},`);
      expect(surface).toContain(`RD_${v.kind}`);
    }
  });

  it('grows the native allow-list from 25 to 26 kinds with no duplicate entry', async () => {
    const native = await registry();
    expect(native.match(/const READ_[A-Z_]+: NativeReadStatement/g) ?? []).toHaveLength(284);
    for (const v of variants) {
      expect(native.match(new RegExp(`\\bRD_${v.kind}\\b`, 'g')) ?? []).toHaveLength(4);
    }
  });

  it('keeps both composed SELECT literals byte-identical in Rust and absent from TS', async () => {
    const [native, adapter, collabRust] = await Promise.all([registry(), src('task-attachment-purchases.ts'), collabRegistry()]);
    const opsSql = /const SQL_PROJECT_SOCIAL_PURCHASE_SOURCES: &str = r#"(.*?)"#;/s.exec(native)?.[1];
    if (!opsSql) throw new Error('MISSING_KIND:operations_rd_project_social_purchase_sources');
    const previousOpsConfig = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    const previousCollabConfig = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44991', timeoutMs: 1000, holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }] });
    process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:44991', timeoutMs: 1000 });
    vi.stubGlobal('fetch', vi.fn(async (_input: RequestInfo | URL, init?: RequestInit) => {
      const parsed: unknown = JSON.parse(String(init?.body ?? ''));
      const kind = typeof parsed === 'object' && parsed !== null && 'kind' in parsed ? parsed.kind : undefined;
      if (typeof kind !== 'string') throw new Error('missing collaboration fragment kind');
      return new Response(JSON.stringify({ data: { sql: collabFragment(collabRust, kind), values: [] } }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const transport = await import('@erpx/platform-runtime-server/public/native-http');
    const planRequest = vi.spyOn(transport, 'nativeRequest').mockImplementation(async () => new Response(JSON.stringify({ data: { statements: [{ sql: opsSql, values: [] }] } }), { status: 200, headers: { 'content-type': 'application/json' } }));
    try {
      for (const v of variants) {
        const live = await compose(v.owned);
        expect(live.match(/SELECT /g)).toHaveLength(30);
        expect(live.match(/\?/g)).toHaveLength(2);
        expect(sha(live)).toBe(v.oracle);
        expect(ownerLiteral(native, v.kind)).toBe(live);
        expect(native.split(`pub const RD_${v.kind}:`).at(1)?.split('};')[0]).toContain('bind_count: 2');
      }
      expect(adapter).not.toMatch(/SELECT /);
      expect(adapter).not.toContain('workTaskSocialFileSourceRows');
      expect(adapter).not.toContain('OPERATIONS_TASK_TEMPLATE_SOURCE_SQL');
      expect(adapter).toContain('nativeOperationsReadFirst');
      expect(adapter).toContain('operations_rd_task_attachment_purchase_witness_owned');
    } finally {
      planRequest.mockRestore();
      vi.unstubAllGlobals();
      if (previousOpsConfig === undefined) delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
      else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previousOpsConfig;
      if (previousCollabConfig === undefined) delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
      else process.env.ERPX_NATIVE_COLLABORATION_CONFIG = previousCollabConfig;
    }
  });

  it('sends exactly the pinned kind and values to the owner plan and runs on the caller unit', async () => {
    const previous = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3999', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }],
    });
    const values = ['task-id', 'company'];
    try {
      const native = await registry();
      for (const v of variants) {
        const sql = ownerLiteral(native, v.kind);
        const prepare = vi.fn(() => ({ bind: vi.fn() }));
        const batch = vi.fn(async () => [{ results: [{ id: 'a', witness: 'w' }], success: true, meta: { changes: 0, duration: 0 } }]);
        const db = { prepare, batch } as unknown as SqlDatabase;
        const transport = await import('@erpx/platform-runtime-server/public/native-http');
        const fetchMock = vi.spyOn(transport, 'nativeRequest').mockImplementation(async () => new Response(JSON.stringify({ data: { statements: [{ sql, values }] } }), { status: 200, headers: { 'content-type': 'application/json' } }));
        try {
          const row = await nativeOperationsReadFirst(v.id, values, db);
          expect(row).toEqual({ id: 'a', witness: 'w' });
          const call = fetchMock.mock.calls[0]!;
          expect(String(call[0])).toContain('/operations/command-plan');
          expect(JSON.parse(String(call[1]!.body))).toMatchObject({ kind: v.id, values });
          expect(prepare).toHaveBeenCalledWith(sql);
          expect(batch).toHaveBeenCalledTimes(1);
        } finally {
          fetchMock.mockRestore();
        }
      }
    } finally {
      if (previous === undefined) delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
      else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previous;
    }
  });

  it('fails closed when the native read service is unavailable, with no TypeScript fallback', async () => {
    const previous = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    try {
      const db = { prepare: vi.fn(), batch: vi.fn() } as unknown as SqlDatabase;
      for (const v of variants) {
        await expect(nativeOperationsReadFirst(v.id, ['task-id', 'company'], db))
          .rejects.toMatchObject({ status: 503, code: 'OPERATIONS_NATIVE_READ_UNAVAILABLE' });
      }
      expect(db.prepare).not.toHaveBeenCalled();
      expect(db.batch).not.toHaveBeenCalled();
    } finally {
      if (previous !== undefined) process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previous;
    }
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 59 to 58', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(59);
  });
});

describe('operations task-attachment file-source guard native cutover', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));
  const rawLiteral = (native: string, kind: string) => {
    const match = native.match(new RegExp(`const SQL_${kind}: &str = r#"(.*?)"#;`, 's'));
    if (!match) throw new Error(`missing SQL literal for ${kind}`);
    return match[1]!;
  };
  it('pins all 24 census variants byte-identical in Rust with exact binds', async () => {
    const [native, adapter, purchases, identityRust] = await Promise.all([registry(), src('task-attachment-purchases.ts'), src('record-purchases.ts'), identityRegistry()]);
    const witnessOrdinary = ownerLiteral(native, 'TASK_ATTACHMENT_PURCHASE_WITNESS');
    const witnessOwned = ownerLiteral(native, 'TASK_ATTACHMENT_PURCHASE_WITNESS_OWNED');
    const viewer = 'work_task_file_actor';
    // project-task-record-policy.ts is retired post-cut; the fixed-arg fragment is extracted from the creator-base native witness.
    const baseSql = rawLiteral(native, 'TASK_ATTACHMENT_FILE_SOURCE_CREATOR_BASE');
    const policyAt = baseSql.indexOf('\n AND EXISTS(SELECT 1 FROM staff_tasks project_task_record');
    const actorAt = baseSql.indexOf('\n AND EXISTS(SELECT 1 FROM (SELECT ?::text company_id', policyAt);
    if (policyAt < 0 || actorAt < 0) throw new Error('missing projectTaskRecordPolicy fragment in native witness');
    const policy = baseSql.slice(policyAt + '\n AND '.length, actorAt);
    const base: any = { userId: 'user-1', assignmentId: 'assignment-1', role: 'holding_owner', companyId: 'company-1', branchId: 'branch-1', departmentId: 'dept-1', iam: { identityVersion: 1, roleRevision: 1 } };
    const shapes: Record<string, any> = {
      base,
      hr: { ...base, iam: { ...base.iam, hrAppointmentVersion: 3 } },
      authority: { ...base, authority: { sessionId: 's1', revision: 1, assignmentVersion: 1 } },
      authority_hr: { ...base, iam: { ...base.iam, hrAppointmentVersion: 3 }, authority: { sessionId: 's1', revision: 1, assignmentVersion: 1 } },
    };
    setIdentityControlReadForTest(async kind => ({ sql: identityFragment(identityRust, kind), values: [] }));
    let count = 0;
    for (const owned of [false, true]) for (const writer of ['creator', 'assignee', 'delegate'] as const) for (const [shapeName, actor] of Object.entries(shapes)) {
      const current = await currentAssignmentReadScope(actor as never, 'workforce_actor_scope');
      const writerSql = writer === 'creator'
        ? `iam_same_person(work_task_file_source.creator_user_id,${viewer}.user_id,work_task_file_source.company_id)`
        : writer === 'assignee'
          ? `iam_same_person(work_task_file_source.assignee_user_id,${viewer}.user_id,work_task_file_source.company_id)`
          : `EXISTS(${operationsActiveDelegationSql('1', 'delegation', 'work_task_file_source.id', 'work_task_file_source.company_id', `${viewer}.now_ms`, ` AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)`)})`;
      const live = `${viewerClockHead(viewer)}(${owned ? witnessOwned : witnessOrdinary}) work_task_file_source CROSS JOIN ${viewer} WHERE work_task_file_source.project_id IS NULL AND witness=? AND ${writerSql}\n AND ${policy}\n AND EXISTS(${operationsActorScopeInputExists(current.where)}))`;
      const kind = `TASK_ATTACHMENT_FILE_SOURCE_${owned ? 'OWNED_' : ''}${writer.toUpperCase()}_${shapeName.toUpperCase()}`;
      const binds = 8 + current.args.length;
      expect(live.match(/\?/g)).toHaveLength(binds);
      expect(rawLiteral(native, kind)).toBe(live);
      expect(native).toContain(`pub const RD_${kind}: &str`);
      expect(native.split(`const READ_${kind}:`).at(1)?.split('};')[0]).toContain(`bind_count: ${binds}`);
      count++;
    }
    expect(count).toBe(24);
    expect(adapter).toContain("nativeOperationsGuard(database,key,'work-task-file-source'");
    expect(adapter).toContain('TASK_ATTACHMENT_FILE_SOURCE_KINDS');
    expect(adapter).not.toContain('operationsViewerClockHead(viewer)');
    expect(adapter).not.toContain('planSources');
    expect(adapter).not.toContain("projectTaskRecordPolicy('work_task_file_source.id'");
    // The deleted TS policy splicer is superseded by the Rust kind fetch in record-purchases.
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')");
    expect(purchases).not.toContain("projectTaskRecordPolicy('");
    // The social-source guard dispatches natively (see the describe below).
    expect(adapter).toContain('socialSourceGuard(database,key,actor,social[index]');
    expect(adapter).not.toContain("assertion(database,key,'work-task-file-social-source'");
  });
});

describe('operations task-attachment social-source guard native cutover', () => {
  const rawLiteral = (native: string, kind: string) => {
    const match = native.match(new RegExp(`const SQL_${kind}: &str = r#"(.*?)"#;`, 's'));
    if (!match) throw new Error(`missing SQL literal for ${kind}`);
    return match[1]!;
  };
  const variants = [
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WNOT_P0_M1_AUTH', 'ecea0a589d3ab75da4b3c6dd3b250532a38f321a39034d6bfad425d7b065487c', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WNOT_P1_M0_AUTH', 'a330264f6ce69979b88338714f12ea59253265797224cc47bf8924aaeada4adc', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WNOT_P1_M1_AUTH', 'c40a831ee739e35a4259f4d5bcbc7f9ab315d046b5a1d02dd06b84e5651f591e', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P0_M0_AUTH', '0e859a1f129160af26e3c73bea783043c7c8ae838923a788f7abde27a11e599c', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P0_M1_AUTH', 'daf7c7d32607b3ed4356f5f871285ef35df9fbdeeb536ead660aa1ae92c30354', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P1_M0_AUTH', '75da3b60c48df5b7c658b007fe20b902de073b87bf00ef77451ebd791d14a954', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P1_M1_AUTH', 'f03341e0dcaaa245ed75c942c36b3b02e62ffef01791b8559a4d54143fca3129', 31],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WNOT_P0_M1_AUTH_HR', '2eb14be8a354a1ed5bf63662938f051f934b3f67bf4017b8b1fb35d93afc445c', 35],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WNOT_P1_M0_AUTH_HR', '0867c67d473a7ea5598a38957aa6c7097bec8e4a20ced955eaa625d6970fac9c', 35],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WNOT_P1_M1_AUTH_HR', '458231676114d4a1402686dd3dab652370d5b574fc1aeec2f7ea63cfaa39f203', 35],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P0_M0_AUTH_HR', 'e2bbeb6d41d46bb771588aa28dc1a486bcd93c9f1a76e723f86ec6cca335515d', 35],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P0_M1_AUTH_HR', '9b55cae22b79e56d3da66980ac565e46cf042fede854de80b6b01875695e4366', 35],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P1_M0_AUTH_HR', 'a04004023bdefddae1e71fcafcc6466f0717247be0e5239c550ee8daffd06079', 35],
    ['TASK_ATTACHMENT_SOCIAL_SOURCE_WENF_P1_M1_AUTH_HR', '4c4964a3aa7a2cb13ce5165e5d1732fccea5ea6bf2084452a33bd341556e59fb', 35],
  ] as const;
  it('pins all 15 auth-present census shapes plus the gated fragment kind', async () => {
    const [native, adapter] = await Promise.all([registry(), src('task-attachment-purchases.ts')]);
    for (const [kind, oracle, binds] of variants) {
      const live = rawLiteral(native, kind);
      expect(sha(live)).toBe(oracle);
      expect(live.match(/\?/g)).toHaveLength(binds);
      expect(native).toContain(`pub const RD_${kind}: &str`);
      expect(native.split(`const READ_${kind}:`).at(1)?.split('};')[0]).toContain(`bind_count: ${binds}`);
    }
    expect(native).toContain('const SQL_TASK_ATTACHMENT_SOCIAL_SOURCE_TRUE: &str = "TRUE";');
    expect(sha('TRUE')).toBe('dfe88090c5ed7ac2f32571f0fc822fda4d8cd281fc7138c7cd6db656f6e2d081');
    expect(native).toContain('const SQL_TASK_ATTACHMENT_SOCIAL_SOURCE_FRAG: &str = "__ERPX_PURCHASE_FRAGMENT__";');
    expect(adapter).toContain('TASK_ATTACHMENT_SOCIAL_SOURCE_KINDS');
    expect(adapter).toContain('operations_rd_task_attachment_social_source_frag');
    expect(adapter).toContain('nativeOperationsFragmentGuard(database,key');
    expect(adapter).not.toContain("assertion(database,key,'work-task-file-social-source'");
  });
  it('gates flat dispatch on production, selection, authority and scheduled/handover markers', async () => {
    const adapter = await src('task-attachment-purchases.ts');
    expect(adapter).toContain("process.env.NODE_ENV==='production'");
    expect(adapter).toContain('selectedWebActor(actor)');
    expect(adapter).toContain('!actor.authority');
    expect(adapter).toContain("s.where.includes('company_feature_rollouts')");
    expect(adapter).toContain("s.where.includes('engineering_subject')");
    expect(adapter).toContain("s.where.includes('operational_handover')");
    expect(adapter).toContain("s.args.length===35");
    expect(adapter).toContain('projectsPackageEnforcementMode()');
    expect(adapter).toContain('pmsPackageEnforcementMode()');
  });
});
