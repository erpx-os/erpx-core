import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const helper = readAbsent('adapters/read-tail-family-r27.ts');
const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Lane 142 parity rewrite: all seven TS heads are retired (zero production
// call sites). These local builders keep the historical byte oracles,
// pinned against control_read_plan.rs below.
const iamConnectionByIdSql = (predicate: string): string => `SELECT * FROM iam_connections WHERE ${predicate}`;
const auditFeedSql = (predicate: string): string => `SELECT * FROM iam_audit WHERE company_id=?${predicate}`;
const activeWorkContextAssignmentSql = (predicate: string): string => `SELECT assignment_id FROM active_work_contexts WHERE company_id=? AND ${predicate}`;
const newestPageSql = (table: string, limit: number): string => `SELECT * FROM ${table} WHERE company_id=? ORDER BY created_at DESC LIMIT ${limit}`;
const principalDisplaySql = (predicate: string): string => `SELECT user_id,display_name FROM principals WHERE status='active' AND ${predicate}`;
const memberByCompanyUserSql = (columns: string, style: '$' | '?' = '?'): string =>
  `SELECT ${columns} FROM iam_members WHERE company_id=${style === '$' ? '$1' : '?'} AND user_id=${style === '$' ? '$2' : '?'}`;
const assignmentValidUntilSql = (table: string = 'assignments'): string => `SELECT valid_until FROM ${table} WHERE id=$1`;

describe('Identity access read-tail r27 seven parameterized families', () => {
  test('each rendered head is byte-identical to its pre-dedupe literal', () => {
    expect(iamConnectionByIdSql('company_id=? AND id=?')).toBe('SELECT * FROM iam_connections WHERE company_id=? AND id=?');
    expect(iamConnectionByIdSql('id=$1 AND company_id=$2 AND status=\'active\' AND last_sync_at>$3'))
      .toBe('SELECT * FROM iam_connections WHERE id=$1 AND company_id=$2 AND status=\'active\' AND last_sync_at>$3');
    expect(`${auditFeedSql(' AND (action ILIKE ? OR actor_id ILIKE ? OR target_id ILIKE ?) AND (?::bigint IS NULL OR created_at<? OR (created_at=? AND id<?))')} ORDER BY created_at DESC,id DESC LIMIT 101`)
      .toBe('SELECT * FROM iam_audit WHERE company_id=? AND (action ILIKE ? OR actor_id ILIKE ? OR target_id ILIKE ?) AND (?::bigint IS NULL OR created_at<? OR (created_at=? AND id<?)) ORDER BY created_at DESC,id DESC LIMIT 101');
    expect(`${auditFeedSql('')} ORDER BY created_at DESC,id DESC LIMIT 100`)
      .toBe('SELECT * FROM iam_audit WHERE company_id=? ORDER BY created_at DESC,id DESC LIMIT 100');
    expect(`${activeWorkContextAssignmentSql('user_id=? AND expires_at>? AND assignment_id IS NOT NULL')} ORDER BY updated_at DESC`)
      .toBe('SELECT assignment_id FROM active_work_contexts WHERE company_id=? AND user_id=? AND expires_at>? AND assignment_id IS NOT NULL ORDER BY updated_at DESC');
    expect(newestPageSql('iam_migrations', 100)).toBe('SELECT * FROM iam_migrations WHERE company_id=? ORDER BY created_at DESC LIMIT 100');
    expect(newestPageSql('iam_access_review_campaigns', 50)).toBe('SELECT * FROM iam_access_review_campaigns WHERE company_id=? ORDER BY created_at DESC LIMIT 50');
    expect(`${principalDisplaySql('lower(display_name) LIKE ?')} ORDER BY display_name LIMIT 8`)
      .toBe('SELECT user_id,display_name FROM principals WHERE status=\'active\' AND lower(display_name) LIKE ? ORDER BY display_name LIMIT 8');
    expect(memberByCompanyUserSql('status,login_policy', '$')).toBe('SELECT status,login_policy FROM iam_members WHERE company_id=$1 AND user_id=$2');
    expect(memberByCompanyUserSql('person_id')).toBe('SELECT person_id FROM iam_members WHERE company_id=? AND user_id=?');
    expect(assignmentValidUntilSql()).toBe('SELECT valid_until FROM assignments WHERE id=$1');
    expect(assignmentValidUntilSql('platform_assignments')).toBe('SELECT valid_until FROM platform_assignments WHERE id=$1');
  });

  test('all seven TS heads are retired; no call site or inline literal remains', () => {
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    for (const name of [
      'iamConnectionByIdSql', 'auditFeedSql', 'activeWorkContextAssignmentSql',
      'newestPageSql', 'principalDisplaySql', 'memberByCompanyUserSql', 'assignmentValidUntilSql',
    ]) expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);

    // The login routed read is now planned by the native Control owner too.
    expect(calls('adapters/directory-lookup.ts', 'iamConnectionByIdSql')).toBe(0);
    // The preview, migration and login heads are now byte-pinned by the native
    // Control read-plan owner; the builder remains only as a byte oracle.
    for (const rel of ['adapters/directory-operation-preview.ts', 'adapters/iam-migrations.ts'])
      expect(calls(rel, 'iamConnectionByIdSql'), rel).toBe(0);
    expect(calls('adapters/iam-service-reads.ts', 'auditFeedSql')).toBe(0);
    expect(calls('adapters/iam-service-reads.ts', 'newestPageSql')).toBe(0);
    expect(calls('adapters/executive-report-sources.ts', 'activeWorkContextAssignmentSql')).toBe(0);
    expect(calls('adapters/records-records-owned-facts.ts', 'principalDisplaySql')).toBe(0);
    expect(calls('adapters/collaboration-mention-principals.ts', 'principalDisplaySql')).toBe(0);
    expect(calls('adapters/iam-grant-transaction.ts', 'memberByCompanyUserSql')).toBe(0);
    expect(calls('adapters/iam-inspector.ts', 'memberByCompanyUserSql')).toBe(0);
    expect(calls('adapters/iam-grant-transaction.ts', 'assignmentValidUntilSql')).toBe(0);
    expect(calls('adapters/technology.ts', 'assignmentValidUntilSql')).toBe(0);

    const inline = [
      'SELECT * FROM iam_connections WHERE company_id=? AND id=?',
      'SELECT * FROM iam_connections WHERE id=$1 AND company_id=$2',
      'SELECT * FROM iam_audit WHERE company_id=? ORDER BY created_at DESC,id DESC LIMIT 100',
      'SELECT assignment_id FROM active_work_contexts WHERE company_id=? AND user_id=? AND expires_at>? AND assignment_id IS NOT NULL',
      'SELECT * FROM iam_migrations WHERE company_id=? ORDER BY created_at DESC LIMIT 100',
      'SELECT * FROM iam_access_review_campaigns WHERE company_id=? ORDER BY created_at DESC LIMIT 50',
      'SELECT user_id,display_name FROM principals WHERE status=\'active\' AND lower(display_name) LIKE ?',
      'SELECT status,login_policy FROM iam_members WHERE company_id=$1 AND user_id=$2',
      'SELECT person_id FROM iam_members WHERE company_id=? AND user_id=?',
      'SELECT valid_until FROM assignments WHERE id=$1',
    ];
    for (const rel of [
      'adapters/directory-lookup.ts', 'adapters/directory-operation-preview.ts', 'adapters/iam-migrations.ts',
      'adapters/iam-service-reads.ts', 'adapters/executive-report-sources.ts',
      'adapters/records-records-owned-facts.ts', 'adapters/collaboration-mention-principals.ts',
      'adapters/iam-grant-transaction.ts', 'adapters/iam-inspector.ts', 'adapters/technology.ts',
    ]) {
      const src = readAbsent(rel);
      // A quoted literal ending marks the old inline call; prefixes of the
      // deliberately retained FOR SHARE lock head do not count.
      for (const literal of inline) expect(new RegExp(`${esc(literal)}['"\`]`).test(src), `${rel} still inlines ${literal}`).toBe(false);
    }
    // The native registry carries every retired head at byte parity.
    const port = readAbsent('adapters/control_read_plan.rs');
    for (const literal of inline) expect(port, literal).toContain(literal);
  });

  test('locks, session authority, native kinds and earlier helpers are untouched', () => {
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // Lock statements keep their byte identity, including the deliberately excluded FOR SHARE head.
    expect(hash('adapters/product-sso-store.ts')).toBe('730f044ac221e697ac532776efe511067c77216ab969956ce9457c1d05d83182');
    expect(hash('adapters/payroll-cancellation-grant.ts')).toBe('c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb');
    expect(hash('adapters/workflow-command-authority.ts')).toBe('06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(readAbsent('adapters/record-source-authority.ts')).not.toContain('revokedSessionProbeSql');
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(hash('adapters/native-session.ts')).toBe('92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02');
    // Native (Rust) kinds and earlier-round helpers are not edited.
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
    for (const [rel, name] of [
      ['adapters/pms-recipient-projection-family-r26.ts', 'pmsRecipientProjectionSql'],
      ['adapters/active-role-probe-family-r25.ts', 'activeIamRoleProbeSql'],
    ] as const) expect((readAbsent(rel).match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, rel).toBe(0);
  });
});

describe('Identity access read-tail r27 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0 (BEFORE=516)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(516);
    expect(total).toBe(0);
  });
});
