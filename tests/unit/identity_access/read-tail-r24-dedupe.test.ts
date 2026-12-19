import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const factsSrc = readAbsent('adapters/workflow-approvals-facts.ts');

describe('Identity access read-tail r24 override authority probe family', () => {
  // The override probe's call sites moved to native lane 12
  // (nativeApprovalCanOverride in the same file); the TS helper and its
  // r33 composition are retired with zero production consumers.
  test('is retired: no helper, no r33 composition, native successor present', () => {
    expect((factsSrc.match(/\boverrideAuthorityProbe\b/g) ?? []).length).toBe(0);
    expect((factsSrc.match(/\bassignmentAuthorityProbeSql\b/g) ?? []).length).toBe(0);
    expect(factsSrc).toContain('nativeApprovalCanOverride');
  });

  test('introduces no write or lock and leaves locks/session authority/native kinds/earlier helpers untouched', () => {
    // lock families remain exactly where they were
    expect(readAbsent('adapters/payroll-cancellation-grant.ts')).toContain('"pc_payroll_cancellation_grant"');
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const PC_PAYROLL_CANCELLATION_LOCK: &str = "pc_payroll_cancellation_lock"');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('SELECT * FROM sso_browser_transactions WHERE id=$1 FOR UPDATE');
    const probeSql = readAbsent('adapters/iam-probe-sql.ts');
    for (const h of [
      'projectAuthorityProbeSql', 'roleAllowsSql', 'samePersonSql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'grantProbeSql',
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

describe('Identity access read-tail r24 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r24 BEFORE=520 baseline (expected 518)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(520);
    expect(total).toBeLessThanOrEqual(518);
  });
});
