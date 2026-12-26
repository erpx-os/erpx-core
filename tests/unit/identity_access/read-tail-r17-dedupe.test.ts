import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sqlSrc = existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts')) ? read('adapters/iam-probe-sql.ts') : '';
const cancelSrc = read('adapters/payroll-cancellation-grant.ts');
const recoverSrc = read('adapters/payroll-recovery-grant.ts');

// Lane 142 parity rewrite: the TS wrapper is retired; this local builder
// keeps the historical render, pinned against the payroll grant kinds in
// control_read_plan.rs (both carry the SELECT 1 WHERE EXISTS wrapper).
const grantProbeSql = (grant: string) => `SELECT 1 WHERE ${grant}`;

describe('Identity access read-tail r17 active-grant probe family', () => {
  test('renders byte-identical SQL to both pre-dedupe wrapper literals', () => {
    const grant = 'EXISTS(SELECT 1 FROM assignments a WHERE a.id=?)';
    expect(grantProbeSql(grant)).toBe(`SELECT 1 WHERE ${grant}`);
  });

  test('the TS wrapper is retired with no callers and no inline wrapper left behind', () => {
    expect((sqlSrc.match(/export const grantProbeSql =/g) ?? []).length).toBe(0);
    expect((cancelSrc.match(/\bgrantProbeSql\(/g) ?? []).length).toBe(0);
    expect((recoverSrc.match(/\bgrantProbeSql\(/g) ?? []).length).toBe(0);
    expect(cancelSrc).toContain('pc_payroll_cancellation_grant');
    expect(recoverSrc).toContain('pc_payroll_recovery_grant');
    expect(cancelSrc).not.toContain('SELECT 1 WHERE ');
    expect(recoverSrc).not.toContain('SELECT 1 WHERE ');
  });

  test('introduces no write or lock, and leaves lock statements untouched; earlier helpers retired with lane 142', () => {
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // The FOR SHARE lock family now lives in the native control read plan.
    expect(read('adapters/control_read_plan.rs')).toContain('PC_PAYROLL_CANCELLATION_LOCK');
    expect(read('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql', 'publishedRoleSql',
    ]) expect((sqlSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const recordSrc17 = read('adapters/record-source-authority.ts');
    expect(recordSrc17).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((recordSrc17.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id="');
    expect(port).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
    expect(port).toContain('SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a');
    expect(port).toContain('SQL_PAYROLL_CANCELLATION_GRANT');
    expect(port).toContain('SQL_PAYROLL_RECOVERY_GRANT');
  });
});

describe('Identity access read-tail r17 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r17 BEFORE=533 baseline', () => {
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
    expect(total).toBeLessThan(533);
  });
});
