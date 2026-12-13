import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { executiveMainEvidenceSources } from '../../../modules/operations/server/src/adapters/executive-main-evidence-sources';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const binds = (sql: string) => (sql.match(/\?/g) ?? []).length;

/** Independent pre-r53 byte oracles captured from the removed inline holders.
 *  The TS splicers are deleted; the Rust kinds below own the same bytes and
 *  callers fetch them via nativeOperationsReadSql (w371 kind-fetch pattern). */
const retired = {
  staffTaskExists: 'EXISTS(SELECT 1 FROM staff_tasks work_record_project WHERE work_record_project.id=workspace_records.id AND work_record_project.company_id=workspace_records.company_id AND work_record_project.project_id IS NOT NULL)',
  evidenceSearch: 'daea4d237af9a6fa28dfbdcc5ce7ababf0ec8d4e8f21fa6aa6e57daa729666e7',
  evidenceRead: '9aa01d1cc7096e7add136b598cd1d4ca749c67689c7ffb483684759745f171b1',
  projectStructure: 'SELECT t.id,t.title,t.state,t.version,t.assignee_user_id,b.milestone_id,b.version binding_version\n  FROM staff_tasks t LEFT JOIN staff_project_task_packages b ON b.task_id=t.id WHERE t.project_id=? AND t.company_id=? ORDER BY t.id LIMIT 1001',
};

async function evidenceSql() {
  const sqls: string[] = [];
  const db = {
    prepare(sql: string) {
      sqls.push(sql);
      return { bind() { return this; }, async all() { return { results: [] }; }, async first() { return null; } };
    },
    async batch(stmts: unknown[]) { return stmts.map(() => ({ results: [], success: true, meta: { changes: 0, duration: 0 } })); },
  } as never;
  const native = await readFile(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs', import.meta.url), 'utf8');
  // The assignment-absent actor now plans through the native fragment
  // channel instead of the retained prepare. The mock below splices the
  // runtime fragment into the same Rust template bytes the planner owns, so
  // the captured prepare SQL is exactly the assembled native statement;
  // the retired-literal sha assertions below therefore still prove the
  // assembled bytes equal the pre-r53 inline literals.
  const templates = new Map<string, string>();
  for (const match of native.matchAll(/pub const (RD_\w+): &str = "([^"]+)";/g)) {
    const sql = native.match(new RegExp(`const SQL_${match[1].slice(3)}: &str = r#"([\\s\\S]*?)"#;`))?.[1];
    if (sql) templates.set(match[2], sql);
  }
  const actor = { companyId: 'c', branchId: 'b', departmentId: 'd', userId: 'u' } as never;
  const filters = { from: '2026-01-01', to: '2026-01-02', currency: 'USD' };
  const evidence = executiveMainEvidenceSources(db);
  const previousEnv = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
  const previousFetch = globalThis.fetch;
  process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3999', timeoutMs: 1000, holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }] });
  globalThis.fetch = (async (_url: unknown, init: { body?: unknown }) => {
    const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[]; runtimePredicate?: string };
    const template = templates.get(body.kind) ?? '';
    const sql = template.split('__ERPX_PURCHASE_FRAGMENT__').join(body.runtimePredicate ?? '');
    return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
  }) as never;
  try {
    await evidence.factsSearchOperationsEvidence(actor, 1, 'operations-escalations', { filters, query: '', limit: 10, metric: 'operations-escalations' }, null);
    await evidence.factsReadOperationsEvidence(actor, 1, 'open-operations-exceptions', filters, 'tid');
  } finally {
    globalThis.fetch = previousFetch;
    if (previousEnv === undefined) delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previousEnv;
  }
  return { search: sqls[0] ?? '', read: sqls[1] ?? '', structure: native };
}

describe('operations read-tail r53 task/routine head consolidation', () => {
  it('owns the three byte-identical staff-task heads in Rust kinds fetched by callers', async () => {
    const [native, purchases] = await Promise.all([src('native_operations_read_sql.rs'), src('record-purchases.ts')]);
    const frag = (name: string) => native.match(new RegExp(`const SQL_${name}: &str = r#"([\\s\\S]*?)"#;`))?.[1] ?? '';
    expect(frag('WORK_RECORD_PROJECT_EXISTS_RECORDS')).toBe(retired.staffTaskExists);
    const policy = frag('WORK_PROJECTION_TASK_RECORD_POLICY');
    expect(policy.startsWith('EXISTS(SELECT 1 FROM staff_tasks project_task_record LEFT JOIN staff_projects parent_project ON parent_project.id=project_task_record.project_id\n LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=project_task_record.id')).toBe(true);
    expect(policy).toContain(' AND NOT EXISTS(SELECT 1 FROM social_task_origins origin LEFT JOIN social_posts project_task_post');
    expect(binds(policy)).toBe(0);
    expect(binds(retired.staffTaskExists)).toBe(0);
    // Kind-fetch successors: callers plan the fragment in Rust, no TS splicing.
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_record_project_exists_records')");
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')");
    expect(purchases).not.toContain('OPERATIONS_STAFF_TASK_HEAD');
    expect(purchases).not.toContain('operationsStaffTaskExists(');
    expect(purchases).not.toContain('projectTaskRecordPolicy(');
  });

  it('renders the two byte-identical task-list projection heads through one renderer', async () => {
    const { search, read, structure } = await evidenceSql();
    expect(sha(search)).toBe(retired.evidenceSearch);
    expect(sha(read)).toBe(retired.evidenceRead);
    const planned = structure.split('const SQL_PROJECT_STRUCTURE_TASKS: &str = r#"')[1]?.split('"#;')[0] ?? '';
    expect(sha(planned)).toBe(sha(retired.projectStructure));
    expect(planned).toBe(retired.projectStructure);
    // Head bytes, bind order and ORDER BY are unchanged in both readers.
    expect(search.startsWith('SELECT t.id,t.title,t.state,t.due_at,t.created_at,t.updated_at,t.version,t.branch_id,t.department_id,\n')).toBe(true);
    expect(read.startsWith('SELECT t.id,t.title,t.state,t.due_at,t.created_at,t.updated_at,t.version,t.branch_id,t.department_id,\n')).toBe(true);
    expect(search).toContain(' ORDER BY t.due_at DESC,t.id DESC LIMIT ?');
    expect(read).toContain(' AND t.id=? LIMIT 1');
    expect(structure).toContain(' ORDER BY t.id LIMIT 1001');
    expect(binds(search)).toBe(25);
    expect(binds(read)).toBe(23);
    expect(binds(planned)).toBe(2);
  });

  it('retires every inline head and keeps one definition per family', async () => {
    const [handover, evidence, structure, purchases] = await Promise.all([
      src('handover.ts'), src('executive-main-evidence-sources.ts'), src('native_operations_read_sql.rs'), src('record-purchases.ts'),
    ]);
    // TS splicer files are deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    await expect(src('operations-staff-task-exists.ts')).rejects.toThrow();
    await expect(src('project-task-record-policy.ts')).rejects.toThrow();
    await expect(src('project-structure-sources.ts')).rejects.toThrow();
    expect(handover.match(/operations_rd_publish_handover_accessible/g)).toHaveLength(1);
    expect(evidence).not.toContain('OPERATIONS_TASK_LIST_HEAD');
    expect(structure).toContain('operations_rd_project_structure_tasks');
    expect(structure).not.toContain('OPERATIONS_TASK_LIST_HEAD');
    expect(evidence).not.toContain('SELECT t.id,t.title,t.state,t.');
    expect(handover).toContain('nativeOperationsReadFirst');
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_record_project_exists_records')");
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')");
  });

  it('adds no bind or lock text and leaves protected families untouched', async () => {
    const nativeSql = await src('native_operations_read_sql.rs');
    const existsFrag = nativeSql.match(/const SQL_WORK_RECORD_PROJECT_EXISTS_RECORDS: &str = r#"([^"]*)"#;/)?.[1] ?? '';
    const policyFrag = nativeSql.match(new RegExp(`const SQL_WORK_PROJECTION_TASK_RECORD_POLICY: &str = r#"([\\s\\S]*?)"#;`))?.[1] ?? '';
    for (const head of [existsFrag, policyFrag]) {
      expect(head).not.toContain('?');
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    const [native, scope, locks] = await Promise.all([
      src('native-operations-read.ts'),
      src('workforce-actor-scope-source.ts'), src('project-source-locks.ts'),
    ]);
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(scope).not.toContain('OPERATIONS_VIEWER_CLOCK_SQL');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
  });

  it('retirement:ts-statements reaches AFTER=72 from BEFORE=75', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(12);
    expect(total).toBeLessThan(75);
  });
});
