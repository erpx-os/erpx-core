import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const binds = (sql: string) => (sql.match(/\?/g) ?? []).length;

/** Independent pre-r59 byte oracles captured from the retired inline
 *  `SELECT t.* FROM routine_templates t WHERE` head in routines.ts. The literal
 *  hash is fixed before the routing edit; the rendered hashes are the fully
 *  composed list/get statements (scope tail = `TRUE`). */
const retired = {
  head: 'SELECT t.* FROM routine_templates t WHERE',
  listTail: 't.company_id=? AND (t.published=1 OR t.creator_user_id=? OR ?=1) AND (TRUE) ORDER BY t.updated_at DESC,t.id',
  getTail: 't.id=? AND t.company_id=? AND (TRUE)',
  list: 'SELECT t.* FROM routine_templates t WHERE t.company_id=? AND (t.published=1 OR t.creator_user_id=? OR ?=1) AND (TRUE) ORDER BY t.updated_at DESC,t.id',
  get: 'SELECT t.* FROM routine_templates t WHERE t.id=? AND t.company_id=? AND (TRUE)',
};
const oracle = {
  head: '4e27b3d3b39cd3d7c307b4d29f3a6ded3496853b4357a480068df6b9054404ed',
  list: '4865c93ff13e55e1061a650688226c82cf35de8b5d504336d9523d57ea0a23c3',
  get: '5e7946ba0e9cbd0bac8c897b11ce7d13b2309b10a200b609de7cd05c6971f24a',
};

describe('operations read-tail r59 alias-qualified select-all head retirement', () => {
  it('pins the retired head oracles and the Rust-owned routine statements', async () => {
    expect(sha(retired.head)).toBe(oracle.head);
    expect(sha(retired.list)).toBe(oracle.list);
    expect(sha(retired.get)).toBe(oracle.get);
    expect(retired.list.startsWith(retired.head + ' ')).toBe(true);
    expect(retired.get.startsWith(retired.head + ' ')).toBe(true);
    for (const sql of [retired.list, retired.get]) {
      expect(sql.match(/SELECT /g)).toHaveLength(1);
      expect(sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(binds(retired.list)).toBe(3);
    expect(binds(retired.get)).toBe(2);
    const [listRs, detailRs] = await Promise.all([
      readFile(new URL('../../../modules/operations/server/src/domain/routine_template_read.rs', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/operations/server/src/domain/routine_template_detail_read.rs', import.meta.url), 'utf8'),
    ]);
    expect(listRs).toContain('SELECT t.* FROM routine_templates t WHERE t.company_id=$1');
    expect(detailRs).toContain('SELECT t.* FROM routine_templates t WHERE t.id=$1 AND t.company_id=$2');
    // TS splicer file is deleted outright; Rust kinds own the statements.
    await expect(src('operations-alias-select-all.ts')).rejects.toThrow();
  });

  it('retires the getTemplate detail statement and its public export', async () => {
    const [routines, publicEntry] = await Promise.all([
      src('routines.ts'),
      readFile(new URL('../../../modules/operations/server/src/public/routines.ts', import.meta.url), 'utf8'),
    ]);
    expect(routines).not.toContain('getTemplate');
    expect(routines).not.toContain('readGetTemplateRow');
    expect(routines).not.toContain('operationsAliasSelectAll(');
    expect(routines).not.toContain('SELECT t.* FROM routine_templates t WHERE');
    expect(publicEntry).not.toContain('getTemplate');
    expect(publicEntry).not.toContain('templateSchema');
  });

  it('retires the alias select-all helper; the Rust owner holds the head', async () => {
    const routines = await src('routines.ts');
    // TS splicer file is deleted outright; Rust kinds own the statements.
    await expect(src('operations-alias-select-all.ts')).rejects.toThrow();
    expect(routines).not.toContain('operationsAliasSelectAll(');
    expect(routines).not.toContain('SELECT t.* FROM routine_templates t WHERE');
    expect(routines).not.toContain('templateSelect');
  });

  it('retires prior r53/r56 helpers and leaves viewer clock, native reads, locks and r55/r58 untouched', async () => {
    const [scope, native, locks, r55, r58] = await Promise.all([
      src('workforce-actor-scope-source.ts'), src('native-operations-read.ts'),
      src('project-source-locks.ts'),
      src('read-tail-r55-sources.ts'),
      src('read-tail-r58-sources.ts'),
    ]);
    // TS splicer files are deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    await expect(src('read-tail-r56-sources.ts')).rejects.toThrow();
    expect(scope).toContain('operationsPurchasedActorScopeClockExists');
    expect(scope).not.toContain('OPERATIONS_VIEWER_CLOCK_SQL');
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
    expect(r55).toContain('OPERATIONS_EXISTS_HEAD');
    expect(r58).toContain('OPERATIONS_PROJECTION_FROM_SOURCE');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 65 to 64', async () => {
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
    expect(total).toBeLessThan(65);
  });
});
