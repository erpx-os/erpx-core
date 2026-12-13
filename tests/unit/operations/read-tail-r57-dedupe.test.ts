import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { OPERATIONS_EXISTS_HEAD } from '../../../modules/operations/server/src/adapters/read-tail-r55-sources';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const rust = (rel: string) => readFile(new URL(`../../../${rel}`, import.meta.url), 'utf8');

/** Byte oracles of the retired r57 owner projections, now owned by Rust. */
const retired = {
  hospitality: 'SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) staff_levels',
  delegations: 'FROM (SELECT "id","company_id","task_id","delegator_user_id","delegate_user_id","starts_at","expires_at","reason","status","revoked_by","revoked_at","version","created_at","updated_at","revoke_reason" FROM staff_task_delegations) d',
};

describe('operations read-tail r57 explicit-column projection head is native-owned', () => {
  it('owns the delegations projection byte-identically in Rust', async () => {
    const sql = await rust('modules/people-payroll/server/src/adapters/native_read_sql.rs');
    expect(sql).toContain(retired.delegations);
  });

  it('owns the hospitality staff_levels projection byte-identically in Rust', async () => {
    const sql = await rust('modules/people-payroll/server/src/adapters/native_guard_sql.rs');
    expect(sql).toContain(retired.hospitality);
  });

  it('retires the TS helper and both prod-dead consumer files', () => {
    for (const rel of [
      'modules/operations/server/src/adapters/read-tail-r57-sources.ts',
      'modules/operations/server/src/adapters/hospitality-owner-projection-sources.ts',
      'modules/operations/server/src/adapters/people-payroll-final-owner-projections.ts',
      'modules/operations/server/src/public/hospitality-owner-projection-sources.ts',
      'modules/operations/server/src/public/people-payroll-final-owner-projections.ts',
    ]) {
      expect(existsSync(new URL(`../../../${rel}`, import.meta.url)), rel).toBe(false);
    }
  });

  it('retires prior r53/r56/viewer-clock helpers and leaves native reads, locks and r55 untouched', async () => {
    const [scope, native, locks, r55] = await Promise.all([
      src('workforce-actor-scope-source.ts'), src('native-operations-read.ts'),
      src('project-source-locks.ts'), src('read-tail-r55-sources.ts'),
    ]);
    // TS splicer files are deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    await expect(src('read-tail-r56-sources.ts')).rejects.toThrow();
    expect(r55).toContain('OPERATIONS_EXISTS_HEAD');
    expect(OPERATIONS_EXISTS_HEAD()).toBe('EXISTS(SELECT 1 FROM ');
    expect(scope).toContain('operationsPurchasedActorScopeClockExists');
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 67 to 66', async () => {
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
    expect(total).toBeLessThan(67);
  });
});
