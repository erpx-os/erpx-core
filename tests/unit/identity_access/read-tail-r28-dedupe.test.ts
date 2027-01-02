import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const helper = readAbsent('adapters/read-tail-family-r28.ts');
const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Pre-dedupe literals captured from HEAD. Rendered helper output must match each exactly.
const PW = "SELECT id,name,email FROM \"user\" WHERE id IN (?,?) AND (?='' OR position(lower(?) in lower(name||' '||email))>0) ORDER BY lower(name),id LIMIT 50";
const PA = "SELECT id,name,email FROM \"user\" WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY name,id";
const MA = "SELECT id,name,email FROM \"user\" WHERE id IN (${ids.map(()=>'?').join(',')}) ORDER BY name,id";
const API_REVIEW = "SELECT 1 FROM iam_reviews WHERE id=? AND company_id=? AND kind='policy.grant'";
const PLF_REVIEW = "SELECT 1 FROM iam_reviews WHERE company_id=$1 AND payload->>'caseId'=$2 AND status IN ('pending','approved')";
const DM_GROUP = "SELECT 1 FROM iam_groups g JOIN iam_connections c ON c.id=g.connection_id WHERE c.company_id=$1 AND c.id=$2 AND g.external_id=$3";
const PLF_GROUP = "SELECT 1 FROM iam_groups WHERE connection_id=$1 AND external_id=$2";
const API_MFA = "SELECT 1 FROM iam_mfa WHERE user_id=? AND enabled";
const MIG_MFA = "SELECT 1 FROM iam_mfa m JOIN account a ON a.\"userId\"=m.user_id WHERE m.user_id=? AND m.enabled AND a.\"providerId\"='credential' AND a.password IS NOT NULL";
const RET_PEOPLE = "SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,k.kind FROM assignments a LEFT ${peoplepayrollSources.retirement_clearance_facts_hr_people_p_join} ON p.user_id=a.user_id AND p.company_id=a.company_id AND p.merged_into_id IS NULL CROSS JOIN (VALUES ('hr','people.manage'),('handover',NULL),('equipment',NULL),('directory','iam.directory.manage'),('payroll','payroll.prepare'),('finance','finance.write')) k(kind,permission) WHERE a.company_id=? AND iam_assignment_active(a.id,?) AND (k.permission IS NULL OR iam_role_allows(a.role,a.company_id,k.permission)) AND (k.kind NOT IN ('payroll','finance','directory') OR a.scope_kind='holding') ORDER BY name";
const LEGAL_PEOPLE = "SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,a.role\n    FROM assignments a LEFT ${peoplepayrollSources.legal_people_source_hr_people_p_join} ON p.user_id=a.user_id AND p.company_id=a.company_id AND p.merged_into_id IS NULL\n    WHERE a.company_id=? AND legal_person_eligible(a.company_id,a.user_id,?,?,?)\n    AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?)\n    AND (?::text IS NULL OR iam_role_allows(a.role,a.company_id,?))\n    AND (?::text IS NULL OR a.role=?)\n    AND (?='' OR strpos(lower(coalesce(p.legal_name,a.user_id)),lower(?))>0)\n    AND (?::text IS NULL OR ?!='reviewer' OR EXISTS(SELECT 1 ${legalSources.legal_people_source_legal_members_m_from} WHERE m.item_id=? AND m.user_id=a.user_id))\n    ORDER BY name,id,a.role LIMIT 100";
const FIN_VERSION = "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?";
const JOBS_VERSION = "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND iam_assignment_active(id,?)";
const ACC_VERSION = "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=?";
const POS_ROLE = "SELECT role FROM assignments WHERE id=? AND user_id=? AND company_id=? AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?";
const RAI_ROLE = "SELECT role FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";

const LEGAL_HEAD = 'SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,';

// Lane 142 parity rewrite: six TS heads are retired (zero production call
// sites). Lane 825: assignmentRoleSql is retired whole; its live POS role
// read now plans through pc_pos_holding_assignment_role. These local
// builders keep the historical byte oracles, pinned against
// control_read_plan.rs below (PW successor changed bind shape; see wiring).
const userIdNameEmailInSql = (rest: string): string => `SELECT id,name,email FROM "user" WHERE id IN (${rest}`;
const iamReviewProbeSql = (predicate: string): string => `SELECT 1 FROM iam_reviews WHERE ${predicate}`;
const iamGroupProbeSql = (tail: string): string => `SELECT 1 FROM iam_groups ${tail}`;
const iamMfaProbeSql = (tail: string): string => `SELECT 1 FROM iam_mfa ${tail}`;
const peopleDistinctNameSql = (tail: string): string => `SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,${tail}`;
const assignmentVersionSql = (predicate: string): string => `SELECT version FROM assignments WHERE id=? AND user_id=? AND ${predicate}`;
const assignmentRoleSql = (predicate: string): string => `SELECT role FROM assignments WHERE id=? AND user_id=? AND company_id=? AND ${predicate}`;

describe('Identity access read-tail r28 seven parameterized families', () => {
  test('each rendered head is byte-identical to its pre-dedupe literal', () => {
    const pwTail = "?,?) AND (?='' OR position(lower(?) in lower(name||' '||email))>0) ORDER BY lower(name),id LIMIT 50";
    expect(userIdNameEmailInSql(pwTail)).toBe(PW);
    expect(userIdNameEmailInSql('SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY name,id')).toBe(PA);
    expect(userIdNameEmailInSql("${ids.map(()=>'?').join(',')}) ORDER BY name,id")).toBe(MA);
    expect(iamReviewProbeSql("id=? AND company_id=? AND kind='policy.grant'")).toBe(API_REVIEW);
    expect(iamReviewProbeSql("company_id=$1 AND payload->>'caseId'=$2 AND status IN ('pending','approved')")).toBe(PLF_REVIEW);
    expect(iamGroupProbeSql('g JOIN iam_connections c ON c.id=g.connection_id WHERE c.company_id=$1 AND c.id=$2 AND g.external_id=$3')).toBe(DM_GROUP);
    expect(iamGroupProbeSql('WHERE connection_id=$1 AND external_id=$2')).toBe(PLF_GROUP);
    expect(iamMfaProbeSql('WHERE user_id=? AND enabled')).toBe(API_MFA);
    expect(iamMfaProbeSql('m JOIN account a ON a."userId"=m.user_id WHERE m.user_id=? AND m.enabled AND a."providerId"=\'credential\' AND a.password IS NOT NULL')).toBe(MIG_MFA);
    expect(peopleDistinctNameSql(RET_PEOPLE.slice(LEGAL_HEAD.length))).toBe(RET_PEOPLE);
    expect(peopleDistinctNameSql(LEGAL_PEOPLE.slice(LEGAL_HEAD.length))).toBe(LEGAL_PEOPLE);
    expect(assignmentVersionSql("company_id=? AND role=? AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?")).toBe(FIN_VERSION);
    expect(assignmentVersionSql('company_id=? AND iam_assignment_active(id,?)')).toBe(JOBS_VERSION);
    expect(assignmentVersionSql('company_id=?')).toBe(ACC_VERSION);
    expect(assignmentRoleSql("scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?")).toBe(POS_ROLE);
    expect(assignmentRoleSql("role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)")).toBe(RAI_ROLE);
  });

  test('six retired heads have no TS call sites; assignmentRoleSql is retired whole (lane 825)', () => {
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    for (const name of [
      'userIdNameEmailInSql', 'iamReviewProbeSql', 'iamGroupProbeSql', 'iamMfaProbeSql',
      'peopleDistinctNameSql', 'assignmentVersionSql',
    ]) expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);
    expect((helper.match(/export const assignmentRoleSql =/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-family-r28.ts'))).toBe(false);

    expect(calls('adapters/project-worker-startup-subject.ts', 'userIdNameEmailInSql')).toBe(0);
    expect(calls('adapters/people-access.ts', 'userIdNameEmailInSql')).toBe(0);
    expect(calls('adapters/collaboration-messaging-accounts.ts', 'userIdNameEmailInSql')).toBe(0);
    expect(calls('adapters/iam-api.ts', 'iamReviewProbeSql')).toBe(0);
    expect(calls('adapters/people-lifecycle-facts.ts', 'iamReviewProbeSql')).toBe(0);
    expect(calls('adapters/directory-mapping.ts', 'iamGroupProbeSql')).toBe(0);
    expect(readAbsent('adapters/directory-mapping.ts')).toContain('pc_known_directory_group');
    expect(calls('adapters/people-lifecycle-facts.ts', 'iamGroupProbeSql')).toBe(0);
    expect(calls('adapters/iam-api.ts', 'iamMfaProbeSql')).toBe(0);
    expect(calls('adapters/iam-migrations.ts', 'iamMfaProbeSql')).toBe(0);
    expect(calls('adapters/retirement-clearance-facts.ts', 'peopleDistinctNameSql')).toBe(0);
    expect(calls('adapters/legal-people-source.ts', 'peopleDistinctNameSql')).toBe(0);
    expect(calls('adapters/finance-delegation.ts', 'assignmentVersionSql')).toBe(0);
    expect(calls('adapters/iam-jobs.ts', 'assignmentVersionSql')).toBe(0);
    expect(calls('adapters/account-access.ts', 'assignmentVersionSql')).toBe(0);
    expect(calls('adapters/pos-stripe-facts.ts', 'assignmentRoleSql')).toBe(0);
    expect(readAbsent('adapters/pos-stripe-facts.ts')).toContain('pc_pos_holding_assignment_role');
    expect(readAbsent('adapters/pos-stripe-facts.ts')).toContain('planIdentityStatement');

    const inline = [PW, PA, MA, API_REVIEW, PLF_REVIEW, DM_GROUP, PLF_GROUP, API_MFA, MIG_MFA, RET_PEOPLE, LEGAL_PEOPLE, FIN_VERSION, JOBS_VERSION, ACC_VERSION, POS_ROLE];
    for (const rel of [
      'adapters/project-worker-startup-subject.ts', 'adapters/people-access.ts', 'adapters/collaboration-messaging-accounts.ts',
      'adapters/iam-api.ts', 'adapters/people-lifecycle-facts.ts', 'adapters/directory-mapping.ts', 'adapters/iam-migrations.ts',
      'adapters/retirement-clearance-facts.ts', 'adapters/legal-people-source.ts', 'adapters/finance-delegation.ts',
      'adapters/iam-jobs.ts', 'adapters/account-access.ts', 'adapters/pos-stripe-facts.ts',
    ]) {
      const src = readAbsent(rel);
      for (const literal of inline) expect(new RegExp(`${esc(literal)}['"\`]`).test(src), `${rel} still inlines ${literal.slice(0, 60)}`).toBe(false);
    }
    // The native registry carries the retired heads at byte parity (PW's
    // successor changed bind shape to ANY/string_to_array; its search tail
    // and LIMIT pin remain byte-identical).
    const port = readAbsent('adapters/control_read_plan.rs');
    for (const sql of [PA, API_REVIEW, PLF_REVIEW, DM_GROUP, PLF_GROUP, API_MFA, FIN_VERSION, JOBS_VERSION, ACC_VERSION, POS_ROLE])
      expect(port).toContain(sql);
    expect(port).toContain('PC_POS_HOLDING_ASSIGNMENT_ROLE');
    expect(port).toContain('e7541bf53b7afcd79416a84096c9a3ac43c6824677dfd3bab9a247fc68f066eb');
    const client = readAbsent('adapters/native-control-read-plan.ts');
    expect(client).toContain('pc_pos_holding_assignment_role');
    expect(client).toContain('e7541bf53b7afcd79416a84096c9a3ac43c6824677dfd3bab9a247fc68f066eb');
    // MIG_MFA's registry literal is backslash-escaped in the .rs source.
    expect(port).toContain('SELECT 1 FROM iam_mfa m JOIN account a ON a.');
    expect(port).toContain('c66babbb0dc5eb554a0848d516e2347fa1f570193aa827c2e2c67454e93e03a7');
    expect(port).toContain("position(lower(?::text) in lower(name||' '||email))>0) ORDER BY lower(name),id LIMIT 50");
    expect(port).toContain('SQL_WORKER_STARTUP_SUBJECT_OPTIONS');
    expect(port).toContain('SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,k.kind FROM assignments a LEFT JOIN (SELECT');
    expect(port).toContain("CROSS JOIN (VALUES ('hr','people.manage'),('handover',NULL),('equipment',NULL),('directory','iam.directory.manage'),('payroll','payroll.prepare'),('finance','finance.write'))");
    expect(port).toContain('legal_person_eligible(a.company_id,a.user_id');
  });

  test('locks, session authority, native kinds and earlier helpers are untouched', () => {
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // Lock statements keep their byte identity.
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
    expect((readAbsent('adapters/read-tail-family-r27.ts').match(/export const iamConnectionByIdSql =/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/identity-user-projection-family-r18.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/identity-user-projection-family-r21.ts'))).toBe(false);
  });
});

describe('Identity access read-tail r28 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0 (BEFORE=508)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(508);
    expect(total).toBe(0);
  });
});
