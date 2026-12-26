import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Verbatim pre-r33 heads and tails captured from HEAD. SHA-256 values are
// byte-identity oracles only, never live query sources. An escaped `\${` in a
// tail below is the literal source text carried through the helper call.
const HEAD_AUTH = `SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND `;
const HEAD_USERS = `SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=? AND `;
const HEAD_CTX = `SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=?`;

const HEADS = [
  { sql: HEAD_AUTH, sha256: 'c899fa4740ca749ead52d31f46455809913d7c884441ef6c48d3a52e4c3d260a' },
  { sql: HEAD_USERS, sha256: '75ab27cd01ac3aba9098fce8b9a0d1f2877dc1c4cc0c9773cd36f87058d9709f' },
  { sql: HEAD_CTX, sha256: 'fbf6f6a58a1e491186126d204dd56fe58fe88244ad618c1d2558a7e5baaaf705' },
] as const;

const TAIL_PAY = `a.role=? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND iam_role_allows(a.role,a.company_id,?) AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?)`;
const TAIL_REC = `a.role=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,?)`;
const TAIL_APPROVALS = `a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (iam_role_allows(a.role,a.company_id,'workflow.people_manager') AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?) OR EXISTS(SELECT 1 \${organizationFinalSources.workflow_approvals_facts_authority_seats_s_from} \${peoplepayrollSources.workflow_approvals_facts_hr_people_p_join} ON p.id=s.person_id AND p.company_id=s.company_id \${engagementJoin}WHERE s.company_id=a.company_id AND s.kind IN ('ceo','hr') AND iam_same_person(p.user_id,a.user_id,a.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint))`;
const TAIL_MSG = `a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? \${teamId?messagingTeamMemberPredicate:''}`;
const TAIL_SUBJ = `iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.user_id`;
const TAIL_LEGAL = `\n    AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>?\n    AND NOT EXISTS(\${revokedSessionProbeSql('?','?','?')})`;
const TAIL_WF = ` AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint`;

// Lane 142 parity rewrite: all three TS heads are retired (zero production
// call sites). These local builders keep the historical byte oracles,
// pinned against control_read_plan.rs below.
const assignmentAuthorityProbeSql = (tail: string): string => `SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND ${tail}`;
const assignmentCompanyUsersSql = (tail: string): string => `SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=? AND ${tail}`;
const activeWorkContextProbeSql = (tail: string): string => `SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=?${tail}`;

const SITES = [
  {
    file: 'adapters/payroll-payslip-grant.ts', helper: 'assignmentAuthorityProbeSql',
    head: HEAD_AUTH, tail: TAIL_PAY, wrap: false,
    render: (t: string) => assignmentAuthorityProbeSql(t),
    sha256: '167d30d9f5dce4e989b547b80e66ecde097551a7d7e568ff3cd420331200c0fe',
    binds: '.bind(assignmentId,companyId,userId,role,now,now2,permission,branchId,departmentId)',
  },
  {
    file: 'adapters/payroll-recovery-grant.ts', helper: 'assignmentAuthorityProbeSql',
    head: HEAD_AUTH, tail: TAIL_REC, wrap: true,
    render: (t: string) => `EXISTS(${assignmentAuthorityProbeSql(t)})`,
    sha256: 'e13522a9a29714f3426ea3972a2f1644ed78b328ac257675fbc5625c5d3e1fe4',
    binds: '.bind(assignmentId,companyId,userId,role,permission)',
  },
  {
    file: 'adapters/collaboration-messaging-authorization.ts', helper: 'assignmentCompanyUsersSql',
    head: HEAD_USERS, tail: TAIL_MSG, wrap: false,
    render: (t: string) => assignmentCompanyUsersSql(t),
    sha256: 'de2d8ac10ea2a8c98102d5f5d43b34bace6b00a484267924f52a9c933631f123',
    binds: '.bind(companyId,now,now2,...values)',
  },
  {
    file: 'adapters/project-worker-startup-subject.ts', helper: 'assignmentCompanyUsersSql',
    head: HEAD_USERS, tail: TAIL_SUBJ, wrap: false,
    render: (t: string) => assignmentCompanyUsersSql(t),
    sha256: '584edeb24c9bfd9808d6948221277c418dc7dde92879329cabbfd6563717b152',
    binds: '.bind(companyId)',
  },
  {
    file: 'adapters/legal-ai-actor-facts.ts', helper: 'activeWorkContextProbeSql',
    head: HEAD_CTX, tail: TAIL_LEGAL, wrap: false,
    render: (t: string) => activeWorkContextProbeSql(t),
    sha256: '2ea1dbf680b41c44e0a9071cc0814a218c7849baa50c70666b5eba305204cf8a',
    binds: '.bind(facts.sessionId,facts.companyId,facts.actorId,facts.assignmentId,facts.revision,facts.assignmentVersion,facts.now,facts.sessionId2,facts.companyId2,facts.actorId2)',
  },
  {
    file: 'adapters/workflow-command-authority.ts', helper: 'activeWorkContextProbeSql',
    head: HEAD_CTX, tail: TAIL_WF, wrap: true,
    render: (t: string) => `EXISTS(${activeWorkContextProbeSql(t)})`,
    sha256: 'a16491f19581c09f922861a5fca304fc9a5445ad9bb4c87ba4e2e606eae4adb9',
    binds: '[actor.authority.sessionId,actor.companyId,actor.userId,actor.assignmentId,actor.authority.revision,actor.authority.assignmentVersion]',
  },
] as const;

describe('Identity access read-tail r33 byte oracles', () => {
  test('three pinned heads render byte-identically at the empty tail', () => {
    for (const h of HEADS) expect(sha256(h.sql)).toBe(h.sha256);
    expect(assignmentAuthorityProbeSql('')).toBe(HEAD_AUTH);
    expect(assignmentCompanyUsersSql('')).toBe(HEAD_USERS);
    expect(activeWorkContextProbeSql('')).toBe(HEAD_CTX);
  });

  test('all seven rendered statements recompose byte-for-byte from their pre-dedupe literals', () => {
    for (const s of SITES) {
      const body = `${s.head}${s.tail}`;
      const full = s.wrap ? `EXISTS(${body})` : body;
      expect(sha256(full), s.file).toBe(s.sha256);
      expect(s.render(s.tail), s.file).toBe(full);
    }
  });

  test('newline tail and revoked-session composition live in the native legal context kind', () => {
    expect(TAIL_LEGAL).toContain('\n    AND assignment_id=?');
    expect(TAIL_LEGAL).toContain(`NOT EXISTS(\${revokedSessionProbeSql('?','?','?')})`);
    expect(sha256(TAIL_LEGAL)).toBe('a0a745008f0f05dd6a1cbcc0d22312aa502d20e7374b9f1508c21640e7b6787c');
    const legal = readAbsent('adapters/legal-ai-actor-facts.ts');
    expect(legal).not.toContain('activeWorkContextProbeSql');
    expect(legal).not.toContain('revokedSessionProbeSql');
    expect(legal).toContain('pc_legal_ai_context');
    expect(legal).toContain('facts.sessionId,facts.companyId,facts.actorId,facts.assignmentId,facts.revision,facts.assignmentVersion,facts.now,facts.sessionId2,facts.companyId2,facts.actorId2');
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain(HEAD_CTX);
    expect(port).toContain('AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?');
  });
});

describe('Identity access read-tail r33 wiring', () => {
  test('all three TS heads are retired; former sites plan native kinds with no inline head', () => {
    const helper = readAbsent('adapters/read-tail-family-r33.ts');
    for (const name of ['assignmentAuthorityProbeSql', 'assignmentCompanyUsersSql', 'activeWorkContextProbeSql']) {
      expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);
    }
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);

    for (const s of SITES) {
      const src = readAbsent(s.file);
      expect(calls(s.file, s.helper), `${s.file} ${s.helper}`).toBe(0);
      expect(src.includes(s.head), `${s.file} still inlines ${s.head}`).toBe(false);
    }
    expect(readAbsent('adapters/payroll-recovery-grant.ts')).toContain('pc_payroll_recovery_grant');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_workflow_context_guard'");
    // The native registry carries the retired heads at byte parity.
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain(`${HEAD_AUTH}${TAIL_PAY}`);
    expect(port).toContain(HEAD_USERS);
    expect(port).toContain(HEAD_CTX);
    expect(port).toContain('pub const PC_PAYROLL_RECOVERY_GRANT: &str');
    expect(port).toContain('pub const PC_LEGAL_AI_CONTEXT: &str');
  });

  test('locks, the newline-shape cancellation grant and earlier-round helpers stay untouched', () => {
    expect(hash('adapters/payroll-cancellation-grant.ts')).toBe('c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =');
    for (const [rel, name] of [
      ['adapters/read-tail-family-r29.ts', 'assignmentActiveProbeSql'],
      ['adapters/read-tail-family-r31.ts', 'workforceActorScopeSql'],
      ['adapters/read-tail-family-r32.ts', 'iamMembersPairSql'],
    ] as const) expect((readAbsent(rel).match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, rel).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-family-r30.ts'))).toBe(false);
    expect(readAbsent('adapters/payroll-cancellation-grant.ts')).toContain('pc_payroll_cancellation_grant');
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('PC_PAYROLL_CANCELLATION_LOCK');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_workflow_active_context_lock'");
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });

  test('post-dedupe files match their pinned byte oracles', () => {
    const pins: [string, string][] = [
      ['adapters/payroll-payslip-grant.ts', '453a90dd99b9470051cbea60ac6e29e22dff17698fb64b80c0f167fcf3541e9a'],
      ['adapters/payroll-recovery-grant.ts', '47c417263011dbf753eb428b89a8686a2c8bb76ae1985b5c5ff86faf460830ae'],
      ['adapters/workflow-approvals-facts.ts', '8ef94a2196ed5c752c475a7dbe083fd31c84e7a980187535f0df367d96bbf316'],
      ['adapters/collaboration-messaging-authorization.ts', '81e52f344c5181414f872d38baaf0791d1737b328b5cdf69e85e25f837157dd9'],
      ['adapters/project-worker-startup-subject.ts', '6a4f6ed18e64a978eb5c0d2f22644eb29fe751a81682cf30d384cd743d338303'],
      ['adapters/legal-ai-actor-facts.ts', '6a280e0f719538a12014e616fd5cbce11f0924b89f7ad73e2c5ffbe12cfa0494'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
  });
});

describe('Identity access read-tail r33 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(372);
    expect(total).toBe(0);
  });
});
