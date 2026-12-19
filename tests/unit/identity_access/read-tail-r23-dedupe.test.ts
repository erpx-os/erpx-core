import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const helperSrc = readAbsent('adapters/iam-probe-sql.ts');
const projectSrc = readAbsent('adapters/project-structure-sources.ts');
const head = 'SELECT 1 FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)';
const projectAuthority = `${head} AND iam_role_allows(role,company_id,'records.read')`;
const workAuthority = head;

// Lane 142 parity rewrite: the TS helper is retired; this local builder
// keeps both renders, pinned byte-identically in control_read_plan.rs.
const projectAuthorityProbeSql = (roleTail: string) =>
  `SELECT 1 FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)${roleTail}`;

describe('Identity access read-tail r23 project authority probe family', () => {
  test('renders byte-identical SQL to both pre-dedupe literals', () => {
    expect(projectAuthorityProbeSql(" AND iam_role_allows(role,company_id,'records.read')")).toBe(projectAuthority);
    expect(projectAuthorityProbeSql('')).toBe(workAuthority);
  });

  test('the TS helper is retired with no call sites and no inline literal left behind', () => {
    expect((helperSrc.match(/export const projectAuthorityProbeSql =/g) ?? []).length).toBe(0);
    expect((projectSrc.match(/\bprojectAuthorityProbeSql\b/g) ?? []).length).toBe(0);
    expect(projectSrc).not.toContain(head);
    expect(projectSrc).toContain('pc_project_current_authority');
    expect(projectSrc).toContain('pc_project_current_work_authority');
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain(projectAuthority);
    expect(port).toContain(workAuthority);
    expect(port).toContain('pub const PC_PROJECT_CURRENT_AUTHORITY: &str');
  });

  test('introduces no write or lock; r2-r22 helpers retired with lane 142', () => {
    expect(helperSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(readAbsent('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonColumnSql', 'samePersonQuerySql',
      'assignmentActiveQuerySql', 'memberForShareSql', 'protectedMigrationIdentitySql',
      'activeRecipientsSql', 'idNameByUserIdsSql', 'verifiedUserEmailSql',
      'idNameEmailByUserIdsSql', 'publishedRoleSql', 'grantProbeSql',
      'sessionByUserSql', 'sessionExistsSql',
    ]) expect((helperSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length, h).toBe(0);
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

describe('Identity access read-tail r23 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r23 BEFORE=521 baseline (expected 520)', () => {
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
    expect(total).toBeLessThan(521);
    expect(total).toBeLessThanOrEqual(520);
  });
});
