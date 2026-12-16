import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { iamMembersProjectionSql, iamMembersProjectionSourceSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r49';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/identity-access/server/src/adapters/people-payroll-final-owner-projections';
import { platformOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/platform-owner-projection-sources';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');

const oracle: Record<string, string> = {};
for (const m of read('adapters/control_read_plan.rs').matchAll(/pub const SQL_SRC_([A-Z_]+): &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/g))
  oracle[`pc_src_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
setIdentityControlReadForTest(async kind => ({ sql: oracle[kind] ?? '', values: [] }));

// Verbatim pre-r49 rendered literals (frozen BEFORE snapshot). Each rendered
// value must stay byte-identical. Source literals were the escaped-quote
// form of BARE inside double-quoted strings.
const BARE = 'SELECT "company_id","user_id","principal_id","person_id","status","login_policy","connection_id","identity_id","version","emergency_until" FROM iam_members';
const ESCAPED = 'SELECT \\"company_id\\",\\"user_id\\",\\"principal_id\\",\\"person_id\\",\\"status\\",\\"login_policy\\",\\"connection_id\\",\\"identity_id\\",\\"version\\",\\"emergency_until\\" FROM iam_members';
const sub = (keyword: 'FROM' | 'JOIN', alias: string) => `${keyword} (${BARE}) ${alias}`;

const FAMILY_FILES = [
  'adapters/people-payroll-final-owner-projections.ts',
  'adapters/platform-owner-projection-sources.ts',
] as const;

describe('Identity access read-tail r49 iam_members projection family', () => {
  test('renders byte-identical bare and subquery fragments', async () => {
    expect(await iamMembersProjectionSql()).toBe(BARE);
    expect(await iamMembersProjectionSourceSql('FROM', 'm')).toBe(sub('FROM', 'm'));
    expect(await iamMembersProjectionSourceSql('JOIN', 'm')).toBe(sub('JOIN', 'm'));
    expect((await platformOwnerProjectionSources()).iam_members).toBe(BARE);
    const pp = await peoplePayrollFinalOwnerProjections();
    expect(pp.directory_operation_facts_iam_members_m_join).toBe(sub('JOIN', 'm'));
    expect(pp.gpo_sources_iam_members_m_from).toBe(sub('FROM', 'm'));
    expect(pp.organization_person_links_iam_members_m_from).toBe(sub('FROM', 'm'));
    expect(pp.profile_work_iam_members_m_from).toBe(sub('FROM', 'm'));
    expect(pp.people_directory_repository_iam_members_m_from).toBe(sub('FROM', 'm'));
  });

  test('the two family files hold no projection literal; the native kind owns the bytes', () => {
    for (const rel of FAMILY_FILES) {
      expect(read(rel), rel).not.toContain(BARE);
      expect(read(rel), rel).not.toContain(ESCAPED);
    }
    const helper = read('adapters/read-tail-family-r49.ts');
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).toContain("'pc_src_iam_members'");
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    let tokens = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) tokens += (readFileSync(p, 'utf8').match(/SELECT "company_id","user_id","principal_id"/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(tokens).toBe(0);
  });

  test('retirement:ts-statements stays strictly below the r49 BEFORE=38 and r16 BEFORE=534 baselines', () => {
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
    expect(total).toBeLessThan(38);
    expect(total).toBeLessThan(47);
    expect(total).toBeLessThan(534);
  });
});
