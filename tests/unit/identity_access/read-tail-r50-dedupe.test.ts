import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { organizationGpoRulesProjectionSql, organizationGpoRulesProjectionSourceSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r50';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/identity-access/server/src/adapters/people-payroll-final-owner-projections';
import { platformOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/platform-owner-projection-sources';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');

const oracle: Record<string, string> = {};
for (const m of read('adapters/control_read_plan.rs').matchAll(/pub const SQL_SRC_([A-Z_]+): &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/g))
  oracle[`pc_src_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
setIdentityControlReadForTest(async kind => ({ sql: oracle[kind] ?? '', values: [] }));

// Verbatim pre-r50 rendered literals (frozen BEFORE snapshot). Each rendered
// value must stay byte-identical. Source literals were the escaped-quote
// form of BARE inside double-quoted strings.
const BARE = 'SELECT "id","company_id","target_kind","target_id","version","revision","connection_id","gpo_id","user_filter_group_id","computer_target_ou_id","active","directory_config_status","directory_config_error","legacy_position_id","last_actor_id","last_reason","updated_at" FROM organization_gpo_rules';
const ESCAPED = 'SELECT \\"id\\",\\"company_id\\",\\"target_kind\\",\\"target_id\\",\\"version\\",\\"revision\\",\\"connection_id\\",\\"gpo_id\\",\\"user_filter_group_id\\",\\"computer_target_ou_id\\",\\"active\\",\\"directory_config_status\\",\\"directory_config_error\\",\\"legacy_position_id\\",\\"last_actor_id\\",\\"last_reason\\",\\"updated_at\\" FROM organization_gpo_rules';
const sub = (keyword: 'FROM' | 'JOIN', alias: string) => `${keyword} (${BARE}) ${alias}`;

const FAMILY_FILES = [
  'adapters/people-payroll-final-owner-projections.ts',
  'adapters/platform-owner-projection-sources.ts',
] as const;

describe('Identity access read-tail r50 organization_gpo_rules projection family', () => {
  test('renders byte-identical bare and subquery fragments', async () => {
    expect(await organizationGpoRulesProjectionSql()).toBe(BARE);
    expect(await organizationGpoRulesProjectionSourceSql('FROM', 'r')).toBe(sub('FROM', 'r'));
    expect(await organizationGpoRulesProjectionSourceSql('JOIN', 'r')).toBe(sub('JOIN', 'r'));
    expect((await platformOwnerProjectionSources()).organization_gpo_rules).toBe(BARE);
    const pp = await peoplePayrollFinalOwnerProjections();
    expect(pp.people_lifecycle_organization_gpo_rules_r_join).toBe(sub('JOIN', 'r'));
  });

  test('the two family files hold no projection literal; the native kind owns the bytes', () => {
    for (const rel of FAMILY_FILES) {
      expect(read(rel), rel).not.toContain(BARE);
      expect(read(rel), rel).not.toContain(ESCAPED);
    }
    const helper = read('adapters/read-tail-family-r50.ts');
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).toContain("'pc_src_gpo_rules'");
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    let tokens = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) tokens += (readFileSync(p, 'utf8').match(/SELECT "id","company_id","target_kind"/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(tokens).toBe(0);
  });

  test('retirement:ts-statements stays strictly below the r50 BEFORE=33 and r49 BEFORE=38 baselines', () => {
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
    expect(total).toBeLessThan(33);
    expect(total).toBeLessThan(38);
    expect(total).toBeLessThan(47);
    expect(total).toBeLessThan(534);
  });
});
