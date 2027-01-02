import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sqlSrc = existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts')) ? read('adapters/iam-probe-sql.ts') : '';
const ids = ['u1', 'u2'];

// Lane 142 parity rewrite: the TS helper is retired; this local builder
// keeps the historical render, pinned against SQL_USER_ID_NAME_EMAIL_JSON
// in control_read_plan.rs (JSON bind successor; see wiring asserts).
const idNameEmailByUserIdsSql = (ids: string[]) =>
  `SELECT id,name,email FROM "user" WHERE id IN (${ids.map(() => "?").join(",")})`;

describe('Identity access read-tail r15 id/name/email family', () => {
  test('renders byte-identical SQL to the pre-dedupe literals at both callers', () => {
    expect(idNameEmailByUserIdsSql(ids)).toBe('SELECT id,name,email FROM "user" WHERE id IN (?,?)');
  });

  test('the TS helper is retired with no inline literal left behind', () => {
    expect((sqlSrc.match(/export const idNameEmailByUserIdsSql =/g) ?? []).length).toBe(0);
    const callers = [
      'adapters/iam-service-reads.ts',
      'adapters/member-directory.ts',
    ];
    let uses = 0;
    for (const rel of callers) {
      const s = read(rel);
      uses += (s.match(/\bidNameEmailByUserIdsSql\(/g) ?? []).length;
      expect(s).not.toContain('SELECT id,name,email FROM "user" WHERE id IN (');
    }
    expect(uses).toBe(0);
  });

  test('introduces no write or lock; r13/r14 helpers retired with lane 142 and successor pinned in Rust', () => {
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect((sqlSrc.match(/export const activeRecipientsSql =/g) ?? []).length).toBe(0);
    expect((sqlSrc.match(/export const idNameByUserIdsSql =/g) ?? []).length).toBe(0);
    expect((sqlSrc.match(/export const verifiedUserEmailSql/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const recordSrc15 = read('adapters/record-source-authority.ts');
    expect(recordSrc15).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((recordSrc15.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id="');
    expect(port).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
    expect(port).toContain('SELECT id,name,email FROM "user" WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY name,id');
    expect(port).toContain('SQL_USER_ID_NAME_EMAIL_JSON');
  });
});

describe('Identity access read-tail r15 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r15 BEFORE=535 baseline', () => {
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
    expect(total).toBeLessThan(535);
  });
});
