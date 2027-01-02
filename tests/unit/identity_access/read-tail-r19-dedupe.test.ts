import { afterEach, describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { identitySourceSql, planIdentityControlRead, setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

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
    const rustString = (name: string) => port.match(new RegExp(`pub const ${name}: &str =\\s*\\n\\s*"((?:[^"\\\\]|\\\\.)*)";`))?.[1]?.replace(/\\"/g, '"') ?? '';
    const complete = rustString('SQL_GUARD_REVOKED_SESSION_PROBE');
    const head = rustString('SQL_GUARD_REVOKED_SESSION_PROBE_HEAD');
    const pg = rustString('SQL_REVOKED_SESSION_QUERY');
    expect(complete).toBe(qmarkProbe);
    expect(pg).toBe(pgProbe);
    expect(head).toBe('SELECT 1 FROM iam_revoked_sessions WHERE session_id=');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port).toContain('1140c036e1318a239ebf7db703456eb28045256c4d640a6fb25dda931cbff1bc');
    expect(port).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
    setIdentityControlReadForTest(async (kind, values) => ({ sql: kind === 'pc_revoked_session_query' ? pg : complete, values }));
    expect(await identitySourceSql('pc_guard_revoked_session_probe')).toBe(qmarkProbe);
    expect(`AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})`).toBe(`AND NOT EXISTS(${qmarkProbe})`);
    expect((await planIdentityControlRead('pc_revoked_session_query', ['session-1', 'company-1', 'user-1'])).sql).toBe(pgProbe);
  });

  test('is retired: no helper file, Rust owns the probe, one native qmark caller, no inline literal left behind', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    expect((legalSrc.match(/\brevokedSessionProbeSql\(/g) ?? []).length).toBe(0);
    expect(legalSrc).toContain('pc_legal_ai_context');
    expect((recordSrc.match(/\brevokedSessionProbeSql\(/g) ?? []).length).toBe(0);
    expect(recordSrc).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((txSrc.match(/\brevokedSessionProbeSql\(/g) ?? []).length).toBe(0);
    for (const inline of [qmarkProbe, pgProbe]) {
      expect(legalSrc).not.toContain(inline);
      expect(recordSrc).not.toContain(inline);
      expect(txSrc).not.toContain(inline);
    }
  });

  test('introduces no write or lock and leaves locks and r13-r18 helpers untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    const port19 = readAbsent('adapters/control_read_plan.rs');
    expect(port19).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe"');
    expect(port19).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port19).toContain('pub const SQL_REVOKED_SESSION_QUERY: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3"');
    expect(port19).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id="');
    expect(readAbsent('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    expect(txSrc).toContain('pc_transaction_assignment_company');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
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
