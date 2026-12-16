import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { platformOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/platform-owner-projection-sources';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/identity-access/server/src/adapters/people-payroll-final-owner-projections';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');

const oracle: Record<string, string> = {};
for (const m of read('adapters/control_read_plan.rs').matchAll(/pub const SQL_SRC_([A-Z_]+): &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/g))
  oracle[`pc_src_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
setIdentityControlReadForTest(async kind => ({ sql: oracle[kind] ?? '', values: [] }));
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const helperSrc = readAbsent('adapters/assignment-projection-source.ts');
const platformSrc = readAbsent('adapters/platform-owner-projection-sources.ts');
const payrollSrc = readAbsent('adapters/people-payroll-final-owner-projections.ts');
const inline = 'SELECT "id","company_id","target_kind","target_id","version","revision","connection_id","gpo_id","user_filter_group_id","computer_target_ou_id","active","directory_config_status","directory_config_error","legacy_position_id","last_actor_id","last_reason","updated_at" FROM organization_gpo_rules';

describe('Identity access read-tail r22 GPO rules projection family', () => {
  test('renders byte-identical SQL to both pre-dedupe wrapper literals', async () => {
    expect((await platformOwnerProjectionSources()).organization_gpo_rules).toBe(inline);
    const join = (await peoplePayrollFinalOwnerProjections()).people_lifecycle_organization_gpo_rules_r_join;
    expect(join).toBe(`JOIN (${inline}) r`);
  });

  test('is literalized in the r50 helper and the r22 helper stays retired', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/assignment-projection-source.ts'))).toBe(false);
    expect((helperSrc.match(/export const organizationGpoRulesProjection =/g) ?? []).length).toBe(0);
    expect((platformSrc.match(/\borganizationGpoRulesProjection\b/g) ?? []).length).toBe(0);
    expect((payrollSrc.match(/\borganizationGpoRulesProjection\b/g) ?? []).length).toBe(0);
    // Superseded by r50 (R8W118) then fam5: the native pc_src_gpo_rules kind
    // owns the bytes; both owners render it byte-identically (oracle above).
    expect(platformSrc).toContain('organizationGpoRulesProjectionSql');
    expect(payrollSrc).toContain('organizationGpoRulesProjectionSourceSql');
    expect(platformSrc).not.toContain(inline.replace(/"/g, '\\"'));
    expect(payrollSrc).not.toContain(`JOIN (${inline.replace(/"/g, '\\"')}) r`);
  });

  test('introduces no write or lock and leaves r2-r21 helpers untouched', () => {
    expect(helperSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(readAbsent('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql', 'publishedRoleSql',
      'grantProbeSql', 'sessionByUserSql', 'sessionExistsSql',
    ]) expect((readAbsent('adapters/iam-probe-sql.ts').match(new RegExp(`export const ${h} =`, 'g')) ?? []).length, h).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    const plan = readAbsent('adapters/control_read_plan.rs');
    expect(plan).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe"');
    expect(plan).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =');
    expect(plan.match(/pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g, '"')).toBe('SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?');
    expect(plan.match(/pub const SQL_REVOKED_SESSION_QUERY: &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g, '"')).toBe('SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3');
    const authority = readAbsent('adapters/record-source-authority.ts');
    expect(authority).toContain("NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((authority.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    expect((readAbsent('adapters/identity-user-projection-family-r18.ts').match(/export const userAttributeByIdSql =/g) ?? []).length).toBe(0);
    expect((readAbsent('adapters/identity-user-projection-family-r21.ts').match(/export const userAttributeByIdExtendedSql =/g) ?? []).length).toBe(0);
  });
});

describe('Identity access read-tail r22 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r22 BEFORE=522 baseline (expected 521)', () => {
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
    expect(total).toBeLessThan(522);
    expect(total).toBeLessThanOrEqual(521);
  });
});

describe('Identity access GPO overview native read retirement', () => {
  const statements = (text: string) => (text.match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
  // The GPO overview read family: TS authority deleted, native owner port owns it.
  const BEFORE = 605;
  const AFTER = 591;

  test('the TypeScript GPO authority files and their SQL are gone', () => {
    for (const rel of ['adapters/gpo-rules.ts', 'application/gpo-rules.ts', 'public/gpo-rules.ts'])
      expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false);
    expect(statements(readAbsent('adapters/native-position-gpo.ts'))).toBe(0);
    expect(readAbsent('adapters/native-position-gpo.ts')).not.toMatch(/\bSELECT\b/i);
  });

  test('the native client serves overview, rules projection and not-required', () => {
    const client = readAbsent('adapters/native-position-gpo.ts');
    for (const [name, kind] of [
      ['nativePositionGpoOverview', 'function'],
      ['nativePositionGpoOverviewForHolding', 'async function'],
      ['nativeGpoRulesOverview', 'async function'],
      ['nativeMarkPositionGpoNotRequired', 'async function'],
    ] as const)
      expect(client, name).toContain(`export ${kind} ${name}`);
    expect(client).toContain("'not-required'");
    expect(client).toContain('/technology/position-gpo');
  });

  test('the owner Rust port carries task status and the guarded not-required write', () => {
    const domain = readAbsent('domain/position_gpo.rs');
    const adapter = readAbsent('adapters/position_gpo_postgres.rs');
    const http = readAbsent('adapters/position_gpo_http.rs');
    expect(domain).toContain('pub fn task_status');
    expect(domain).toContain('pub fn present_gpo_task');
    expect(domain).toContain('pub const NOT_REQUIRED_OPERATION');
    expect(adapter).toContain('"tasks": tasks');
    expect(adapter).toContain("disposition='not_required'");
    expect(http).toContain('not-required');
  });

  test('retirement:ts-statements records the GPO family drop and stays retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += statements(readFileSync(p, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(BEFORE);
    expect(total).toBeLessThanOrEqual(AFTER);
  });
});
