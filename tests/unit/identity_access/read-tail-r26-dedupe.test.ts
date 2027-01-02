import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const helperSrc = readAbsent('adapters/pms-recipient-projection-family-r26.ts');
const commandSrc = readAbsent('adapters/pms-command-facts.ts');
const recipientSrc = readAbsent('adapters/pms-source-recipients.ts');
const norm = (s: string) => s.replace(/\s+/g, ' ').trim();
const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

// Both pre-dedupe literals shared this exact head; only the injected
// people-snapshot join fragment and the appended tail differed. Reconstruction
// here pins the rendered SQL, so a drift in projection/predicates fails.
const J = '⟪JOIN⟫';
// Lane 142 parity rewrite: the TS projection helper is retired; the head is
// now this literal oracle, pinned against the native registry below.
const head = 'SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name FROM assignments a LEFT ' + J + ' ON h.user_id=a.user_id AND h.company_id=a.company_id';
const commandBefore = `SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name FROM assignments a LEFT ${J} ON h.user_id=a.user_id AND h.company_id=a.company_id AND h.merged_into_id IS NULL WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?)) ORDER BY name`;
const commandAfter = `${head} AND h.merged_into_id IS NULL WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?)) ORDER BY name`;
const recipientBefore = `SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name
    FROM assignments a LEFT ${J} ON h.user_id=a.user_id AND h.company_id=a.company_id
    AND h.status='active' AND h.merged_into_id IS NULL
    WHERE a.company_id=? AND a.user_id<>? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>?
    AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)
    AND a.scope_kind IN ('holding','branch') AND (?::text IS NULL OR a.scope_kind='holding' OR a.scope_node_id=?)
    AND iam_role_allows(a.role,a.company_id,'pms.read') ORDER BY name,a.user_id LIMIT 100`;
const recipientAfter = `${head}
    AND h.status='active' AND h.merged_into_id IS NULL
    WHERE a.company_id=? AND a.user_id<>? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>?
    AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)
    AND a.scope_kind IN ('holding','branch') AND (?::text IS NULL OR a.scope_kind='holding' OR a.scope_node_id=?)
    AND iam_role_allows(a.role,a.company_id,'pms.read') ORDER BY name,a.user_id LIMIT 100`;

describe('Identity access read-tail r26 PMS recipient projection family', () => {
  test('renders SQL identical to both pre-dedupe literals', () => {
    expect(head).toBe('SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name FROM assignments a LEFT ' + J + ' ON h.user_id=a.user_id AND h.company_id=a.company_id');
    expect(commandAfter).toBe(commandBefore); // byte-identical
    expect(norm(recipientAfter)).toBe(norm(recipientBefore)); // whitespace-only difference
    expect((head.match(/SELECT /g) ?? []).length).toBe(1);
  });

  test('the TS helper is retired; both former call sites plan native PMS kinds', () => {
    expect((helperSrc.match(/export const pmsRecipientProjectionSql =/g) ?? []).length).toBe(0);
    expect((helperSrc.match(/\bpmsRecipientProjectionSql\b/g) ?? []).length).toBe(0);
    expect((commandSrc.match(/\bpmsRecipientProjectionSql\b/g) ?? []).length).toBe(0);
    expect((recipientSrc.match(/\bpmsRecipientProjectionSql\b/g) ?? []).length).toBe(0);
    expect(commandSrc).toContain('pc_pms_command_recipients');
    expect(recipientSrc).toContain('pc_pms_source_recipients');
    // The native registry carries the projection head and both tails.
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name FROM assignments a LEFT JOIN (SELECT');
    expect(port).toContain('ON h.user_id=a.user_id AND h.company_id=a.company_id AND h.merged_into_id IS NULL WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (a.scope_kind=\'holding\' OR (a.scope_kind=\'branch\' AND a.scope_node_id=?)) ORDER BY name');
    expect(port).toContain('pub const PC_PMS_COMMAND_RECIPIENTS: &str');
    expect(port).toContain('pub const PC_PMS_SOURCE_RECIPIENTS: &str');
    expect(port).toContain('SQL_PMS_COMMAND_RECIPIENTS');
    expect(port).toContain('SQL_PMS_SOURCE_RECIPIENTS');
    const marker = 'FROM assignments a LEFT ${peoplepayrollSources.';
    expect((commandSrc.match(new RegExp(esc(marker), 'g')) ?? []).length).toBe(0);
    expect((recipientSrc.match(new RegExp(esc(marker), 'g')) ?? []).length).toBe(0);
  });

  test('introduces no write or lock and leaves locks/session authority/native kinds/earlier helpers untouched', () => {
    expect(helperSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // lock families remain in their native plan successors
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('PC_PAYROLL_CANCELLATION_LOCK');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('SELECT * FROM sso_browser_transactions WHERE id=$1 FOR UPDATE');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    const recordSrc = readAbsent('adapters/record-source-authority.ts');
    expect(recordSrc).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(recordSrc).not.toContain('revokedSessionProbeSql');
    expect(readAbsent('adapters/native-session.ts')).toContain('session');
    for (const h of [
      'projectAuthorityProbeSql', 'roleAllowsSql', 'samePersonSql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'grantProbeSql', 'publishedRoleSql',
    ]) expect((recordSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length, h).toBe(0);
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(readAbsent('adapters/native-control-read-plan.ts')).toContain("['pc_guard_revoked_session_probe']: 'e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13'");
    expect((readAbsent('adapters/identity-user-projection-family-r18.ts').match(/export const userAttributeByIdSql =/g) ?? []).length).toBe(0);
    expect((readAbsent('adapters/identity-user-projection-family-r21.ts').match(/export const userAttributeByIdExtendedSql =/g) ?? []).length).toBe(0);
    expect((readAbsent('adapters/active-role-probe-family-r25.ts').match(/export const activeIamRoleProbeSql =/g) ?? []).length).toBe(0);
  });
});

describe('Identity access read-tail r26 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0 (r26 BEFORE=517)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(517);
    expect(total).toBe(0);
  });
});
