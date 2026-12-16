import { afterEach, describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { revokedSessionProbeSql } from '../../../modules/identity-access/server/src/adapters/iam-probe-sql';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const sqlSrc = readAbsent('adapters/iam-probe-sql.ts');
const legalSrc = readAbsent('adapters/legal-ai-actor-facts.ts');
const recordSrc = readAbsent('adapters/record-source-authority.ts');
const txSrc = readAbsent('adapters/iam-transactions.ts');

const qmarkProbe = 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?';
const pgProbe = 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3';

describe('Identity access read-tail r19 revoked-session probe family', () => {
  afterEach(() => setIdentityControlReadForTest(undefined));

  test('renders byte-identical SQL to every pre-dedupe caller literal', async () => {
    const port = readAbsent('adapters/control_read_plan.rs');
    const head = port.match(/pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g, '"') ?? '';
    setIdentityControlReadForTest(async () => ({ sql: head, values: [] }));
    expect(await revokedSessionProbeSql('?', '?', '?')).toBe(qmarkProbe);
    expect(`AND NOT EXISTS(${await revokedSessionProbeSql('?', '?', '?')})`).toBe(`AND NOT EXISTS(${qmarkProbe})`);
    expect(await revokedSessionProbeSql('$1', '$2', '$3')).toBe(pgProbe);
  });

  test('is one live owner helper with one remaining qmark caller, no inline literal left behind', () => {
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(1);
    // The legal-actor caller moved to the native PC_LEGAL_AI_CONTEXT kind
    // (wave14); record-source-authority is the remaining TS caller.
    expect((legalSrc.match(/\brevokedSessionProbeSql\(/g) ?? []).length).toBe(0);
    expect(legalSrc).toContain('pc_legal_ai_context');
    expect((recordSrc.match(/\brevokedSessionProbeSql\(/g) ?? []).length).toBe(1);
    expect((txSrc.match(/\brevokedSessionProbeSql\(/g) ?? []).length).toBe(0);
    for (const inline of [qmarkProbe, pgProbe]) {
      expect(legalSrc).not.toContain(inline);
      expect(recordSrc).not.toContain(inline);
      expect(txSrc).not.toContain(inline);
    }
  });

  test('introduces no write or lock and leaves locks and r13-r18 helpers untouched', () => {
    const family = sqlSrc.slice(sqlSrc.indexOf('export const revokedSessionProbeSql'));
    expect(family).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // Lock and control-plane read statements stay inline; no lock changed.
    expect(readAbsent('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    expect(txSrc).toContain('pc_transaction_assignment_company');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);
    // Earlier-round iam-probe helpers are retired in lane 142.
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql', 'publishedRoleSql',
      'grantProbeSql',
    ]) expect((sqlSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length).toBe(0);
    expect((readAbsent('adapters/identity-user-projection-family-r18.ts').match(/export const userAttributeByIdSql =/g) ?? []).length).toBe(0);
  });
});

describe('Identity access read-tail r19 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r19 BEFORE=530 baseline (r21 lowered 528 to 522)', () => {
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
    expect(total).toBeLessThan(530);
    expect(total).toBeLessThanOrEqual(522);
  });
});
