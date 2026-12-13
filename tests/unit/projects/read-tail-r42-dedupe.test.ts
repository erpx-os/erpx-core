import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
describe('Projects read-tail r42 closed row-source head family', () => {
  test('lane 902: the TS row-source prefix retired with the native reads', () => {
    const obl = src('package-obligations.ts');
    // The dead prefix was never executed (its only consumer read `.args`);
    // the Rust projects_rd_package_obligations kind owns the settlement read.
    expect(obl.match(/SELECT \* FROM /g)).toBeNull();
    expect(obl).not.toContain('tableRowsSql');
    expect(obl).not.toContain('projectRowsSql');
    expect(obl).not.toContain('projectPackageSettlementSources');
    expect(obl).toContain('projects_rd_package_obligations');
    expect(obl).toContain('server-only');
  });

  test('locks, native SQL and cross-owner projections are excluded and unchanged', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('final-root-owner-projection-sources.ts')).toContain(
      'const quotedProjection = (columns: string, relation: string) => selectProjectionFrom(columns, relation);');
    // The folded head region emits no write, lock or native text.
    const head = obl.slice(0, obl.indexOf('export async function projectPackageObligations'));
    expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    // r29/r41 bare heads now delegate to the r45 owner body head; the other
    // head families keep their own definitions. Only the row-source prefix is
    // folded here.
    expect(() => src('read-tail-r29.ts')).toThrow();
    for (const helper of ['read-tail-r41.ts']) {
      expect(src(helper)).toContain("from './read-tail-r45'");
      expect(src(helper).match(/SELECT /g)).toBeNull();
    }
    expect(() => src('read-tail-r39.ts')).toThrow();
    expect(() => src('read-tail-r37.ts')).toThrow();
    for (const helper of ['read-tail-r40.ts']) {
      expect(src(helper).match(/SELECT /g)).toBeNull();
      expect(src(helper)).toContain('canonical-read-heads.json');
    }
    expect(obl).not.toContain("from './read-tail-r42'");
  });

  test('retirement:ts-statements is 72 after r42 (BEFORE=73)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Lane 238 retired the settlement aggregate with the native read: only the
    // projects row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(73);
  });
});
