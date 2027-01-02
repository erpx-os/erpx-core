import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const helperSrc = readAbsent('adapters/active-role-probe-family-r25.ts');
const techSrc = readAbsent('adapters/technology.ts');
const peopleSrc = readAbsent('adapters/people-template-attributes.ts');

// Both pre-dedupe literals shared this exact head; only the fixed
// published-revision suffix differed. The two originals are reconstructed
// verbatim here so byte-identical rendering is asserted, not merely shape.
const head = "SELECT 1 FROM iam_roles WHERE id=$1 AND company_id IN ('*',$2) AND status='active'";
const techBefore = `${head} AND published_revision=$3`;
const peopleBefore = head;

describe('Identity access read-tail r25 active role probe family', () => {
  test('both pre-dedupe literals live byte-identically in their native owners', () => {
    // Lane 142 parity rewrite: the TS renderer is retired. The revision
    // variant is SQL_ACTIVE_IAM_ROLE_REVISION in control_read_plan.rs; the
    // plain variant is the native lane 12 / user-management statement.
    expect(readAbsent('adapters/control_read_plan.rs')).toContain(techBefore);
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const PC_ACTIVE_IAM_ROLE_REVISION: &str');
    expect(readAbsent('adapters/native_lane_12/postgres.rs')).toContain(peopleBefore);
    expect(readAbsent('adapters/user_management_postgres.rs')).toContain(peopleBefore);
  });

  test('the TS helper is retired with zero production call sites after lane 12 (r25 had two)', () => {
    expect((helperSrc.match(/export const activeIamRoleProbeSql =/g) ?? []).length).toBe(0);
    expect((helperSrc.match(/\bactiveIamRoleProbeSql\b/g) ?? []).length).toBe(0);
    expect((techSrc.match(/\bactiveIamRoleProbeSql\b/g) ?? []).length).toBe(0); // retired to the native plan
    // Lane 12 moved the people-template active-role read to the native owner.
    expect((peopleSrc.match(/\bactiveIamRoleProbeSql\b/g) ?? []).length).toBe(0);
    expect(peopleSrc).toContain("from './native-lane-12/client'");
    const headMarker = "FROM iam_roles WHERE id=$1 AND company_id IN ('*',$2) AND status='active'";
    expect((techSrc.match(new RegExp(headMarker.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'g')) ?? []).length).toBe(0);
    expect((peopleSrc.match(new RegExp(headMarker.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'g')) ?? []).length).toBe(0);
  });

  test('introduces no write or lock and leaves locks/session authority/native kinds/earlier helpers untouched', () => {
    expect(helperSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // lock families remain exactly where they were
    expect(readAbsent('adapters/payroll-cancellation-grant.ts')).toContain('"pc_payroll_cancellation_grant"');
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const PC_PAYROLL_CANCELLATION_LOCK: &str = "pc_payroll_cancellation_lock"');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('SELECT * FROM sso_browser_transactions WHERE id=$1 FOR UPDATE');
    const probeSql = readAbsent('adapters/iam-probe-sql.ts');
    for (const h of [
      'projectAuthorityProbeSql', 'roleAllowsSql', 'samePersonSql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'grantProbeSql', 'publishedRoleSql',
    ]) expect((probeSql.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length, h).toBe(0);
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

describe('Identity access read-tail r25 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0 (r25 BEFORE=518)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(518);
    expect(total).toBe(0);
  });
});
