import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { iamMemberVersionProbeSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r34';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;
const tailOracle: Record<string, string> = {};
for (const m of readAbsent('adapters/control_read_plan.rs').matchAll(/pub const SQL_(TAIL_[A-Z0-9_]+): &str =\s*"((?:[^"\\]|\\.)*)";/g))
  tailOracle[`pc_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
const stubTail = () => setIdentityControlReadForTest(async kind => ({ sql: tailOracle[kind] ?? '', values: [] }));
afterEach(() => setIdentityControlReadForTest(undefined));

// Verbatim pre-r34 heads captured from HEAD. SHA-256 values are byte-identity
// oracles only, never live query sources. An escaped `${` in a head below is
// the literal source text carried through the helper call.
const WF_FROM = '${organizationSources.workflow_role_facts_organization_nodes_from}';
const SVC_FROM = '${organizationSources.iam_service_organization_nodes_from}';

// Lane 142 parity rewrite: the workflow-role and IAM-service node heads are
// retired from TS (zero production call sites); these local builders keep
// the historical byte oracles and are pinned against control_read_plan.rs.
const workflowRoleNodeProbeSql = (from: string, kind: 'branch' | 'department'): string =>
  `SELECT 1 ${from} WHERE id=? AND company_id=staff.company_id AND kind='${kind}' AND status='active'`;
const iamServiceNodeSubquerySql = (from: string, order: 'branch-first' | 'company-first'): string =>
  `SELECT id ${from} WHERE ${order === 'branch-first' ? 'branch_id=? AND company_id=?' : 'company_id=? AND branch_id=?'}`;

const HEADS = [
  { name: 'wfBranch', sql: `SELECT 1 ${WF_FROM} WHERE id=? AND company_id=staff.company_id AND kind='branch' AND status='active'`, sha256: '447bcc0b1b85f00f63bf1bdcd020c38cfaf93d53e1bee3f5f85dbc70377e7c9b' },
  { name: 'wfDept', sql: `SELECT 1 ${WF_FROM} WHERE id=? AND company_id=staff.company_id AND kind='department' AND status='active'`, sha256: 'c379bc70ab8046bd9e032aa6b3aee23561f59ab2018898366fdb0860a522f3ad' },
  { name: 'svcBranchCompany', sql: `SELECT id ${SVC_FROM} WHERE branch_id=? AND company_id=?`, sha256: 'fec1a8d57e4cdb6a2fbeaeefe3a578d642bdd61802db0d60bdc1cfd2d85bb789' },
  { name: 'svcCompanyBranch', sql: `SELECT id ${SVC_FROM} WHERE company_id=? AND branch_id=?`, sha256: '3e67ba9fb70d2269ee85976288b209b518f4fc0800b486ddce0bf749baba499a' },
  { name: 'mvCast', sql: 'SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text', sha256: '5190c1793ffaed8fd14c979781ee7d3cef883fcd05f4e3d10cad5f5acda0c558' },
  { name: 'mvSocial', sql: 'SELECT version FROM iam_members m WHERE m.company_id=${company} AND m.user_id=${user}', sha256: 'ae5f479f9503f4c8aeb9047640c94b645c92fde98ffe3c0133159022c558f24b' },
  { name: 'mvGrant', sql: 'SELECT version FROM iam_members WHERE company_id=grant_row.company_id AND user_id=grant_row.user_id', sha256: '0e0a94e478551bc5f432543beb5fdc2d449d6821f46a05e88619139e276d4c50' },
  { name: 'mvPlain', sql: 'SELECT version FROM iam_members WHERE company_id=? AND user_id=?', sha256: 'f2ad98ba42f861a1fbde3cd0aa1a03414013eaed46561e5e836b5e9d43d5e1b3' },
  { name: 'mvReport', sql: 'SELECT m.version FROM iam_members m WHERE m.company_id=g.company_id AND m.user_id=g.user_id', sha256: 'da42b513f9fa635d8bf16f438685922cfef8720868bbb901902be2a4e56586b7' },
] as const;

// Each entry: file, helper name, exact rendered call expression (source text),
// the inline head it replaced, and the unchanged bind expression.
const SITES = [
  {
    file: 'adapters/workflow-role-facts.ts', helper: 'workflowRoleNodeProbeSql',
    call: "workflowRoleNodeProbeSql(organizationSources.workflow_role_facts_organization_nodes_from,'branch')",
    head: HEADS[0].sql, wraps: 'EXISTS(', uses: 2,
    bind: '.bind(scope.company_id,now,now,scope.company_id,now,now,scope.branch_id,scope.department_id,scope.branch_id,scope.branch_id,scope.department_id,scope.department_id)',
  },
  {
    file: 'adapters/workflow-role-facts.ts', helper: 'workflowRoleNodeProbeSql',
    call: "workflowRoleNodeProbeSql(organizationSources.workflow_role_facts_organization_nodes_from,'department')",
    head: HEADS[1].sql, wraps: 'EXISTS(', uses: 2,
    bind: 'scope.department_id,',
  },
  {
    file: 'adapters/iam-service-reads.ts', helper: 'iamServiceNodeSubquerySql',
    call: "iamServiceNodeSubquerySql(organizationSources.iam_service_organization_nodes_from,'branch-first')",
    head: HEADS[2].sql, wraps: 'IN (', uses: 2,
    bind: '.bind(actor.companyId, ...(actor.platform ? [] : [actor.companyId]), self ? actor.userId : null, self ? actor.userId : null,',
  },
  {
    file: 'adapters/iam-service-reads.ts', helper: 'iamServiceNodeSubquerySql',
    call: "iamServiceNodeSubquerySql(organizationSources.iam_service_organization_nodes_from,'company-first')",
    head: HEADS[3].sql, wraps: 'IN (', uses: 1,
    bind: '.bind(actor.companyId, hasPermission(actor, iamPermission(actor, "iam.review")) &&',
  },
  {
    file: 'adapters/iam-store.ts', helper: 'iamMemberVersionProbeSql',
    call: "iamMemberVersionProbeSql('cast')",
    head: HEADS[4].sql, wraps: 'COALESCE((', uses: 1,
    bind: 'iam?.identityVersion ?? null,actor.companyId,actor.userId,iam?.identityVersion ?? null,actor.role',
  },
  {
    file: 'adapters/queued-social-source-authority.ts', helper: 'iamMemberVersionProbeSql',
    call: "iamMemberVersionProbeSql('interp',company,user)",
    head: HEADS[5].sql, wraps: 'COALESCE((', uses: 1,
    bind: ")=${number(`${iam}->>'identityVersion'`)}",
  },
  {
    file: 'adapters/executive-authority-source.ts', helper: 'iamMemberVersionProbeSql',
    call: "iamMemberVersionProbeSql('grant')",
    head: HEADS[6].sql, wraps: 'COALESCE((', uses: 1,
    bind: 'iam?.identityVersion??null,iam?.identityVersion??null,',
  },
  {
    file: 'adapters/record-source-authority.ts', helper: 'iamMemberVersionProbeSql',
    call: "iamMemberVersionProbeSql('plain')",
    head: HEADS[7].sql, wraps: 'COALESCE((', uses: 1,
    bind: 'iam?.identityVersion??null,actor.companyId,actor.userId,iam?.identityVersion??null,iam?.emergencyUntil??null',
  },
  {
    file: 'adapters/executive-report-sources.ts', helper: 'iamMemberVersionProbeSql',
    call: "iamMemberVersionProbeSql('report')",
    head: HEADS[8].sql, wraps: 'COALESCE((', uses: 1,
    bind: 'guard33(key: string, value: "transfer-target"',
  },
] as const;

describe('Identity access read-tail r34 byte oracles', () => {
  test('all nine pinned heads carry the recorded SHA-256 and render byte-identically', async () => {
    stubTail();
    for (const h of HEADS) expect(sha256(h.sql), h.name).toBe(h.sha256);
    const rendered = [
      workflowRoleNodeProbeSql(WF_FROM, 'branch'),
      workflowRoleNodeProbeSql(WF_FROM, 'department'),
      iamServiceNodeSubquerySql(SVC_FROM, 'branch-first'),
      iamServiceNodeSubquerySql(SVC_FROM, 'company-first'),
      await iamMemberVersionProbeSql('cast'),
      await iamMemberVersionProbeSql('interp', '${company}', '${user}'),
      await iamMemberVersionProbeSql('grant'),
      await iamMemberVersionProbeSql('plain'),
      await iamMemberVersionProbeSql('report'),
    ];
    rendered.forEach((sql, i) => {
      expect(sql, HEADS[i].name).toBe(HEADS[i].sql);
      expect(sha256(sql), HEADS[i].name).toBe(HEADS[i].sha256);
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    });
  });

  test('closed unions keep bind placeholders and WHERE order intact', async () => {
    stubTail();
    expect(iamServiceNodeSubquerySql(SVC_FROM, 'branch-first')).toContain('WHERE branch_id=? AND company_id=?');
    expect(iamServiceNodeSubquerySql(SVC_FROM, 'company-first')).toContain('WHERE company_id=? AND branch_id=?');
    expect(await iamMemberVersionProbeSql('cast')).toContain('company_id=?::text AND user_id=?::text');
    expect(await iamMemberVersionProbeSql('plain')).toContain('company_id=? AND user_id=?');
    expect(await iamMemberVersionProbeSql('grant')).toContain('company_id=grant_row.company_id AND user_id=grant_row.user_id');
    expect(await iamMemberVersionProbeSql('report')).toContain('m.company_id=g.company_id AND m.user_id=g.user_id');
    expect(await iamMemberVersionProbeSql('interp', 'A', 'B')).toBe('SELECT version FROM iam_members m WHERE m.company_id=A AND m.user_id=B');
  });
});

describe('Identity access read-tail r34 wiring', () => {
  test('retired node heads have no TS call sites; the member-version head stays live at two callers', () => {
    const helper = readAbsent('adapters/read-tail-family-r34.ts');
    for (const name of ['workflowRoleNodeProbeSql', 'iamServiceNodeSubquerySql'])
      expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);
    expect((helper.match(/export const iamMemberVersionProbeSql =/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);

    expect(calls('adapters/workflow-role-facts.ts', 'workflowRoleNodeProbeSql')).toBe(0);
    expect(calls('adapters/iam-service-reads.ts', 'iamServiceNodeSubquerySql')).toBe(0);
    // Live member-version callers keep their exact rendered calls and binds.
    expect(calls('adapters/queued-social-source-authority.ts', 'iamMemberVersionProbeSql')).toBe(2);
    expect(readAbsent('adapters/queued-social-source-authority.ts')).toContain("await iamMemberVersionProbeSql('interp',company,user)");
    expect(calls('adapters/record-source-authority.ts', 'iamMemberVersionProbeSql')).toBe(2);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("await iamMemberVersionProbeSql('plain')");
    // Former cast/grant/report sites moved to native kinds; iam-store's
    // unused import of the still-live helper is retired (lane 738).
    expect(calls('adapters/iam-store.ts', 'iamMemberVersionProbeSql')).toBe(0);
    expect(calls('adapters/executive-authority-source.ts', 'iamMemberVersionProbeSql')).toBe(0);
    expect(calls('adapters/executive-report-sources.ts', 'iamMemberVersionProbeSql')).toBe(0);
    for (const s of SITES.filter((site) => site.helper !== 'iamMemberVersionProbeSql')) {
      const src = readAbsent(s.file);
      expect(src.includes(s.call), `${s.file} still calls ${s.call}`).toBe(false);
      expect(src.includes(s.head), `${s.file} inlines ${s.head}`).toBe(false);
    }
    // The native registry carries the retired node heads at byte parity.
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain("WHERE id=? AND company_id=staff.company_id AND kind='branch' AND status='active'");
    expect(port).toContain("WHERE id=? AND company_id=staff.company_id AND kind='department' AND status='active'");
    expect(port).toContain('organization_nodes WHERE branch_id=? AND company_id=?');
    expect(port).toContain('organization_nodes WHERE company_id=? AND branch_id=?');
  });

  test('locks, session authority, native kinds and r1-r33 helpers stay untouched', () => {
    expect(hash('adapters/payroll-cancellation-grant.ts')).toBe('c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("await identitySourceSql('pc_guard_revoked_session_probe')");
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('SQL_GUARD_REVOKED_SESSION_PROBE: &str');
    expect((readAbsent('adapters/read-tail-family-r28.ts').match(/export const assignmentRoleSql =/g) ?? []).length).toBe(0);
    for (const [rel, name] of [
      ['adapters/read-tail-family-r27.ts', 'iamConnectionByIdSql'],
      ['adapters/read-tail-family-r29.ts', 'assignmentActiveProbeSql'],
      ['adapters/read-tail-family-r31.ts', 'workforceActorScopeSql'],
      ['adapters/read-tail-family-r32.ts', 'iamMembersPairSql'],
      ['adapters/read-tail-family-r33.ts', 'assignmentAuthorityProbeSql'],
    ] as const) expect((readAbsent(rel).match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, rel).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-family-r30.ts'))).toBe(false);
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_workflow_active_context_lock'");
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    // Payroll cancellation grant delegates to the native kind in
    // control_read_plan.rs (PC_PAYROLL_CANCELLATION_GRANT); no TS lock remains.
    expect(readAbsent('adapters/payroll-cancellation-grant.ts')).toContain('pc_payroll_cancellation_grant');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });

  test('post-dedupe files match their pinned byte oracles', () => {
    const pins: [string, string][] = [
      ['adapters/read-tail-family-r34.ts', '4af68d05177a504e2297e690314096e97b9b1571266e1be61f81cc2685d6b774'],
      ['adapters/workflow-role-facts.ts', '5080ac49f1f472858e1a5f931190107cbaca46176dd1a40b4d4dd34942371377'],
      ['adapters/iam-service-reads.ts', '1c1a16619de81aebce7db0a59bc6643ea734ac5d42b115f16484aba4cb32ca78'],
      ['adapters/iam-store.ts', '5edee4fe79cd60253d98d114f5f4c918c468b898dd8058058411fbacf4517851'],
      ['adapters/queued-social-source-authority.ts', '64dff9636bc601e1a0c02e298560b43bd1019f080f3837088cf8f5d49ccae389'],
      ['adapters/executive-authority-source.ts', '97894dfd7c3fe4936679efad13eb6348f902dac76925dda54aefd238baf5f1d4'],
      ['adapters/record-source-authority.ts', '99ab2aff908ed915976f47958c03958c8335670118d6c284d656ae4dbf4ba62a'],
      ['adapters/executive-report-sources.ts', '0e76dacf40b9edc9c55d26619b2df5a9be71bd427d18c5651b49c36f4b00f8bf'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
  });

  test('the iam-service people reader moved to the People Payroll owner registry', () => {
    const reads = readAbsent('adapters/iam-service-reads.ts');
    expect(reads).not.toContain('peoplepayrollSources.iam_service_hr_people_from');
    expect(reads).not.toContain('peoplepayrollSources.iam_service_hr_engagements_e_from');
    expect(reads).toContain("import {identityServicePeopleScope} from '@erpx/people-payroll-server/public/iam-subject-facts';");
    expect(reads).toContain('identityServicePeopleScope<{');
    const registry = readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/native_read_sql.rs'), 'utf8');
    expect(registry).toContain('pub const RD_IAM_SERVICE_PEOPLE_SCOPE: &str = "people_payroll_rd_iam_service_people_scope";');
    expect(registry).toContain('FROM hr_people) hr_people WHERE company_id=? AND status=\'active\'');
    expect(registry).toContain('e.person_id=hr_people.id AND e.status=\'active\' AND (e.branch_id=? OR e.department_id=?)');
  });
});

describe('Identity access read-tail r34 retirement check', () => {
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
    expect(total).toBeLessThan(468);
    expect(total).toBe(0);
  });
});
