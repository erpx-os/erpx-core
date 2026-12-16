import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { assignmentsProjectionSql, assignmentsProjectionSourceSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r48';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/identity-access/server/src/adapters/people-payroll-final-owner-projections';
import { platformOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/platform-owner-projection-sources';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');

const oracle: Record<string, string> = {};
for (const m of read('adapters/control_read_plan.rs').matchAll(/pub const SQL_SRC_([A-Z_]+): &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/g))
  oracle[`pc_src_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
setIdentityControlReadForTest(async kind => ({ sql: oracle[kind] ?? '', values: [] }));

// Verbatim pre-r48 literals. Each rendered value must stay byte-identical.
const BARE = 'SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments';
const sub = (keyword: 'FROM' | 'JOIN', alias: string) => `${keyword} (${BARE}) ${alias}`;

const FAMILY_FILES = [
  'adapters/people-payroll-final-owner-projections.ts',
  'adapters/platform-owner-projection-sources.ts',
] as const;

describe('Identity access read-tail r48 assignments projection family', () => {
  test('renders byte-identical bare and subquery fragments', async () => {
    expect(await assignmentsProjectionSql()).toBe(BARE);
    expect(await assignmentsProjectionSourceSql('FROM', 'a')).toBe(sub('FROM', 'a'));
    expect(await assignmentsProjectionSourceSql('JOIN', 'a')).toBe(sub('JOIN', 'a'));
    expect((await platformOwnerProjectionSources()).assignments).toBe(BARE);
    const pp = await peoplePayrollFinalOwnerProjections();
    expect(pp.executive_report_sources_assignments_a_from).toBe(sub('FROM', 'a'));
    expect(pp.executive_report_sources_assignments_r_from).toBe(sub('FROM', 'r'));
    expect(pp.executive_report_sources_assignments_from).toBe(sub('FROM', 'assignments'));
    expect(pp.executive_report_sources_assignments_a_join).toBe(sub('JOIN', 'a'));
  });

  test('the family files hold no projection literal; the native kind owns the bytes', () => {
    for (const rel of FAMILY_FILES) expect(read(rel), rel).not.toContain(BARE);
    const helper = read('adapters/read-tail-family-r48.ts');
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).toContain("'pc_src_assignments'");
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    let tokens = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) tokens += (readFileSync(p, 'utf8').match(/SELECT "id","user_id","role","modules_json"/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(tokens).toBe(0);
  });

  test('the native registry pins the same inner projection byte-identically', () => {
    expect(read('adapters/control_read_plan.rs')).toContain(`(${BARE}) a`);
  });

  test('retirement:ts-statements stays strictly below the r48 BEFORE=47 and r16 BEFORE=534 baselines', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) {
          total += (readFileSync(p, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(47);
    expect(total).toBeLessThan(534);
  });
});
