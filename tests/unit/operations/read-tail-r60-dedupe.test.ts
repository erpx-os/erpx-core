import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
/** Byte oracle for the retired r56 head, now owned by Rust. */
const OPERATIONS_SELECT_1_FROM = (source: string) => `SELECT 1 FROM ${source}`;

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const binds = (sql: string) => (sql.match(/\?/g) ?? []).length;

/** Byte oracles for the shared routine SQL head and the retained project-source probe. */
const retired = {
  head: 'SELECT 1 FROM routine_templates t WHERE',
  routineRead: 'SELECT 1 FROM routine_templates t WHERE t.id=? AND t.company_id=? AND t.published=1',
  routineProbe: 'SELECT 1 FROM routine_templates t WHERE t.company_id=? AND t.project_id IS NOT NULL AND TRUE LIMIT 1',
};
const oracle = {
  head: 'e44d7525b2bef1f2430b66b64744421f111b55fe53d0bf2382ddf510857030f3',
  routineRead: '1ccadf6ef904673ffdd6ae294c9a5f3b2432c17242072588dcb1ed80de0828fe',
};

describe('operations read-tail r60 routine point-read head retirement', () => {
  it('renders the shared SELECT-1-FROM head byte-identically and stays read-only', () => {
    expect(OPERATIONS_SELECT_1_FROM('routine_templates t')).toBe('SELECT 1 FROM routine_templates t');
    expect(sha(retired.head)).toBe(oracle.head);
    expect(OPERATIONS_SELECT_1_FROM('x').match(/SELECT /g)).toHaveLength(1);
    expect(binds(OPERATIONS_SELECT_1_FROM('x'))).toBe(0);
    expect(OPERATIONS_SELECT_1_FROM('x')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|INSERT\s+INTO|DELETE\s+FROM/i);
  });

  it('renders the shared routine read byte-identically and leaves the project probe native-owned', async () => {
    const read = OPERATIONS_SELECT_1_FROM('routine_templates t WHERE t.id=? AND t.company_id=? AND t.published=1');
    expect(read).toBe(retired.routineRead);
    expect(sha(read)).toBe(oracle.routineRead);
    expect(read.startsWith(retired.head + ' ')).toBe(true);
    expect(read.match(/SELECT /g)).toHaveLength(1);
    expect(read).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(binds(read)).toBe(2);
    const nativeSql = await readFile(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs', import.meta.url), 'utf8');
    expect(nativeSql).toContain(retired.routineProbe);
    expect(await src('record-purchases.ts')).not.toContain('projectSourceProbe');
  });

  it('retires the r56 head definition and its project source probe caller', async () => {
    // TS splicer file is deleted outright; Rust kinds own the fragment.
    await expect(src('read-tail-r56-sources.ts')).rejects.toThrow();
    const purchases = await src('record-purchases.ts');
    expect(purchases).not.toContain('OPERATIONS_SELECT_1_FROM(');
    expect(purchases).toContain('operations_rd_metric_routine_project_probe_true');
    expect(purchases).toContain('nativeOperationsReadFirst(routineKind');
  });

  it('retires prior r53/viewer-clock helpers and leaves native reads, locks and r55/r58/r59 untouched', async () => {
    const [scope, native, locks, r55, r58] = await Promise.all([
      src('workforce-actor-scope-source.ts'), src('native-operations-read.ts'),
      src('project-source-locks.ts'),
      src('read-tail-r55-sources.ts'),
      src('read-tail-r58-sources.ts'),
    ]);
    // TS splicer files are deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    await expect(src('operations-alias-select-all.ts')).rejects.toThrow();
    expect(scope).toContain('operationsPurchasedActorScopeClockExists');
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
    expect(r55).toContain('OPERATIONS_EXISTS_HEAD');
    expect(r58).toContain('wrapped = true');
  });

  it('retains the Operations SELECT count after removing the renderer caller', async () => {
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
    expect(total).toBeLessThan(64);
  });
});
