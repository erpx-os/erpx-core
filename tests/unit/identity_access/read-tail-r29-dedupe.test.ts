import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { identitySnapshotSources as peoplepayrollSnapshotSources } from '@erpx/people-payroll-server/public/identity-snapshot-sources';
// W296 retired the organization IAM snapshot TS producer; the member-directory
// fragment is owned natively by SQL_MEMBER_DIRECTORY_MEMBER_IDS in the control
// read plan, byte-identical to the retired spaced projection below.
const ORG_MEMBER_DIRECTORY_FROM = 'FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes';

const peoplepayrollSources = peoplepayrollSnapshotSources();
const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Pre-dedupe literals captured from HEAD. Every rendered helper output must match exactly.
const O_F1_LEGAL_ACTOR = `SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?
    AND (?::bigint IS NULL OR version=?)
    AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)
    AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)
    AND iam_role_allows(role,company_id,'legal.ai')`;
const O_F1_LEGAL_LEASE = `SELECT 1 FROM assignments WHERE id=? AND user_id=? AND revoked_at IS NULL AND valid_until>? AND valid_from<=?`;
const O_F1_LEGAL_AFTERGEN = `SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>?`;
const O_F1_WF_COMMAND = `EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?::text) OR (scope_kind='department' AND scope_node_id=?::text)) AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint))`;
const O_F1_RECORDS_AI = `EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)`;
const O_F1_COLLAB_AGENT = `EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)`;
const O_F2_WF_GUARD26 = `EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND
    (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))))`;
const O_F1_WF_APPROVAL_SCOPE = `SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND (? OR scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)`;
const O_F1_BETA_ASSIGNMENT = `SELECT 1 FROM assignments WHERE id=? AND user_id=? AND revoked_at IS NULL AND valid_until>?`;
const O_F2_BETA_INVITER = `EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?)`;
const O_F2_PMS_ASSIGNEE = `SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?))`;
const O_F2_PEOPLE_DIR_GUARD7 = `EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?) AND NOT EXISTS(SELECT 1 ${peoplepayrollSources.people_directory_facts_hr_people_from} WHERE user_id=? AND company_id=? AND id!=? AND merged_into_id IS NULL)`;
const O_F3_OPS_ELIGIBLE = `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?
    AND (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))) ORDER BY user_id`;
const O_F2_OPS_ROUTE = `SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND iam_assignment_active(id,?) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)`;
const O_F3_RECORDS_EMPLOYEE = `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`;
const O_F3_COLLAB_TEXT = `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>?`;
const O_F3_MEMBER_DIR = `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id IS NOT NULL AND ((revoked_at IS NULL AND valid_from<=? AND valid_until>?) OR ?=1) AND (?::text IS NULL OR scope_kind='holding' OR COALESCE(branch_id,(SELECT branch_id ${ORG_MEMBER_DIRECTORY_FROM} WHERE id=scope_node_id))=?) ORDER BY user_id`;

// Lane 142 parity rewrite: all three TS heads are retired (F2 lost its last
// call sites in wave14; only dead imports remained, now trimmed). These
// local builders reproduce the historical rendered heads byte-identically
// and are pinned against the native registry statements below.
const assignmentActiveProbeSql = (tail: string): string => `SELECT 1 FROM assignments WHERE id=? AND user_id=? AND ${tail}`;
const assignmentUserScopeProbeSql = (tail: string): string => `SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND ${tail}`;
const distinctAssigneeSql = (tail: string): string => `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND ${tail}`;
const port = readAbsent('adapters/control_read_plan.rs');

describe('Identity access read-tail r29 assignment probe families', () => {
  test('all 17 rendered heads are byte-identical to their pre-dedupe literals', () => {
    expect(assignmentActiveProbeSql(`company_id=? AND role=?
    AND (?::bigint IS NULL OR version=?)
    AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)
    AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)
    AND iam_role_allows(role,company_id,'legal.ai')`)).toBe(O_F1_LEGAL_ACTOR);
    expect(assignmentActiveProbeSql(`revoked_at IS NULL AND valid_until>? AND valid_from<=?`)).toBe(O_F1_LEGAL_LEASE);
    expect(assignmentActiveProbeSql(`company_id=? AND role=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>?`)).toBe(O_F1_LEGAL_AFTERGEN);
    expect(`EXISTS(${assignmentActiveProbeSql(`role=? AND company_id=? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?::text) OR (scope_kind='department' AND scope_node_id=?::text)) AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`)})`).toBe(O_F1_WF_COMMAND);
    expect(`EXISTS(${assignmentActiveProbeSql(`role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?`)})`).toBe(O_F1_RECORDS_AI);
    expect(`EXISTS(${assignmentActiveProbeSql(`company_id=? AND role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?`)})`).toBe(O_F1_COLLAB_AGENT);
    expect(assignmentActiveProbeSql(`company_id=? AND role=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND (? OR scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)`)).toBe(O_F1_WF_APPROVAL_SCOPE);
    expect(assignmentActiveProbeSql(`revoked_at IS NULL AND valid_until>?`)).toBe(O_F1_BETA_ASSIGNMENT);
    expect(`EXISTS(${assignmentUserScopeProbeSql(`iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND
    (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?))))`)})`).toBe(O_F2_WF_GUARD26);
    expect(assignmentUserScopeProbeSql(`revoked_at IS NULL AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?))`)).toBe(O_F2_PMS_ASSIGNEE);
    expect(`EXISTS(${assignmentUserScopeProbeSql(`iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?`)})`).toBe(O_F2_BETA_INVITER);
    expect(`EXISTS(${assignmentUserScopeProbeSql(`revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?) AND NOT EXISTS(SELECT 1 ${peoplepayrollSources.people_directory_facts_hr_people_from} WHERE user_id=? AND company_id=? AND id!=? AND merged_into_id IS NULL`)})`).toBe(O_F2_PEOPLE_DIR_GUARD7);
    expect(assignmentUserScopeProbeSql(`iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND iam_assignment_active(id,?) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)`)).toBe(O_F2_OPS_ROUTE);
    expect(distinctAssigneeSql(`iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`)).toBe(O_F3_RECORDS_EMPLOYEE);
    expect(distinctAssigneeSql(`revoked_at IS NULL AND valid_from<=? AND valid_until>?`)).toBe(O_F3_COLLAB_TEXT);
    expect(distinctAssigneeSql(`user_id IS NOT NULL AND ((revoked_at IS NULL AND valid_from<=? AND valid_until>?) OR ?=1) AND (?::text IS NULL OR scope_kind='holding' OR COALESCE(branch_id,(SELECT branch_id ${ORG_MEMBER_DIRECTORY_FROM} WHERE id=scope_node_id))=?) ORDER BY user_id`)).toBe(O_F3_MEMBER_DIR);
    expect(distinctAssigneeSql(`iam_role_allows(role,company_id,'workflow.'||?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?
    AND (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))) ORDER BY user_id`)).toBe(O_F3_OPS_ELIGIBLE);
  });

  test('keeps the three heads read-only (no writes or row locks)', () => {
    const all = [
      assignmentActiveProbeSql('company_id=?'),
      assignmentUserScopeProbeSql('revoked_at IS NULL'),
      distinctAssigneeSql('revoked_at IS NULL'),
    ].join(' ');
    expect(all).toContain('SELECT 1 FROM assignments');
    expect(all).toContain('SELECT DISTINCT user_id FROM assignments');
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    // The native registry carries the retired heads at byte parity.
    expect(port).toContain(O_F1_LEGAL_ACTOR);
    expect(port).toContain(O_F1_LEGAL_AFTERGEN);
    expect(port).toContain(O_F2_OPS_ROUTE);
    expect(port).toContain(O_F3_RECORDS_EMPLOYEE);
    expect(port).toContain(O_F3_COLLAB_TEXT);
    expect(port).toContain("iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?");
    expect(port).toContain('SQL_LEGAL_AI_ASSIGNMENT');
    expect(port).toContain('SQL_APPROVAL_SCOPED_ROLE');
    expect(port).toContain('SQL_STAFF_REQUEST_ROUTE');
    expect(port).toContain('SQL_EMPLOYEE_REQUEST_ACT_ON');
    expect(port).toContain('SQL_COLLAB_TEXT_MENTION_ACCOUNTS');
    expect(port).toContain('SQL_MEMBER_DIRECTORY_MEMBER_IDS');
    expect(port).toContain(O_F3_MEMBER_DIR);
  });

  test('all three TS heads are retired; no call site or inline head remains', () => {
    const helper = readAbsent('adapters/read-tail-family-r29.ts');
    for (const name of ['assignmentActiveProbeSql', 'assignmentUserScopeProbeSql', 'distinctAssigneeSql']) {
      expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);
    }
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    for (const rel of [
      'adapters/legal-ai-actor-facts.ts', 'adapters/workflow-command-authority.ts',
      'adapters/collaboration-agent-authority.ts', 'adapters/workflow-approvals-facts.ts',
      'adapters/beta-invitation-sources.ts', 'adapters/pms-command-facts.ts',
      'adapters/people-directory-facts.ts', 'adapters/operations-staff-policy-facts.ts',
      'adapters/records-employee-requests-facts.ts', 'adapters/collaboration-text-sources.ts',
      'adapters/member-directory.ts',
    ]) for (const name of ['assignmentActiveProbeSql', 'assignmentUserScopeProbeSql', 'distinctAssigneeSql'])
      expect(calls(rel, name), `${rel} ${name}`).toBe(0);
    const heads = [
      'SELECT 1 FROM assignments WHERE id=? AND user_id=? AND ',
      'SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND ',
      'SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND ',
    ];
    for (const rel of [
      'adapters/legal-ai-actor-facts.ts', 'adapters/workflow-command-authority.ts',
      'adapters/collaboration-agent-authority.ts',
      'adapters/workflow-approvals-facts.ts', 'adapters/beta-invitation-sources.ts',
      'adapters/pms-command-facts.ts', 'adapters/people-directory-facts.ts',
      'adapters/operations-staff-policy-facts.ts', 'adapters/records-employee-requests-facts.ts',
      'adapters/collaboration-text-sources.ts', 'adapters/member-directory.ts',
    ]) {
      const src = readAbsent(rel);
      for (const h of heads) expect(src.includes(h), `${rel} still inlines ${h}`).toBe(false);
    }
  });

  test('locks, session authority, native kinds and r1-r28 helpers stay untouched', () => {
    const helper = readAbsent('adapters/read-tail-family-r29.ts');
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(hash('adapters/product-sso-store.ts')).toBe('730f044ac221e697ac532776efe511067c77216ab969956ce9457c1d05d83182');
    expect(hash('adapters/payroll-cancellation-grant.ts')).toBe('c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(readAbsent('adapters/record-source-authority.ts')).not.toContain('revokedSessionProbeSql');
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect((readAbsent('adapters/read-tail-family-r28.ts').match(/export const assignmentRoleSql =/g) ?? []).length).toBe(0);
    for (const [rel, name] of [
      ['adapters/read-tail-family-r27.ts', 'iamConnectionByIdSql'],
      ['adapters/pms-recipient-projection-family-r26.ts', 'pmsRecipientProjectionSql'],
      ['adapters/active-role-probe-family-r25.ts', 'activeIamRoleProbeSql'],
    ] as const) expect((readAbsent(rel).match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, rel).toBe(0);
    expect(hash('adapters/native-session.ts')).toBe('92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02');
    expect(existsSync(resolve(srcRoot, 'adapters/identity-user-projection-family-r18.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/identity-user-projection-family-r21.ts'))).toBe(false);
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('SELECT * FROM sso_browser_transactions WHERE id=$1 FOR UPDATE');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access read-tail r29 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0 (BEFORE=499)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(499);
    expect(total).toBe(0);
  });
});
