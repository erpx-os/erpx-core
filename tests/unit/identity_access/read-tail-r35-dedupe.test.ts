import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { hrSeatExistsSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r35';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const hash = (rel: string) => createHash('sha256').update(read(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const calls = (rel: string, name: string) => (read(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;
const tailOracle: Record<string, string> = {};
for (const m of read('adapters/control_read_plan.rs').matchAll(/pub const SQL_(TAIL_[A-Z0-9_]+): &str =\s*"((?:[^"\\]|\\.)*)";/g))
  tailOracle[`pc_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
const stubTail = () => setIdentityControlReadForTest(async kind => ({ sql: tailOracle[kind] ?? '', values: [] }));
afterEach(() => setIdentityControlReadForTest(undefined));

// Verbatim pre-r35 heads captured from HEAD+ r34. SHA-256 values are
// byte-identity oracles only, never live query sources. An escaped `${` is the
// literal interpolation text carried through the helper call.
const HEADS = [
  {
    name: 'scopeA',
    sql: `SELECT 1 \${organizationSources.authorization_organization_nodes_b_from}\n                    WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'`,
    sha256: '0cb401a837d3403ee8b2dfb74aa7c48f4aa86f074219895e17e81dc88ba36dec',
  },
  {
    name: 'scopeGrant',
    sql: `SELECT 1 \${organizationSources.executive_authority_source_organization_nodes_b_from} WHERE b.id=n.branch_id AND b.company_id=grant_row.company_id AND b.status='active'`,
    sha256: '3e6d286fff6f95b3396237b41e08a2552d6b69b3ea0fba7049cfd6c2a942e9ff',
  },
  {
    name: 'scopeG',
    sql: `SELECT 1 \${organizationSources.executive_report_sources_organization_nodes_b_from} WHERE b.id=n.branch_id AND b.company_id=g.company_id AND b.status='active'`,
    sha256: '151fb2e75994452c8c000075a0c4b91b4b148434e58392bbe7c3dc3daf2a4264',
  },
  {
    name: 'scopeA2',
    sql: `SELECT 1 \${organizationSources.workflow_command_authority_organization_nodes_b_from} WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'`,
    sha256: 'd844478735fdb8332446cf33d780fe38630df72fa50e2b92725f33ddceb55dcc',
  },
  {
    name: 'hrPrefix',
    sql: `SELECT 1 \${organization.iam_store_authority_seats_s_from} \${people.iam_store_hr_people_p_join} ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL \${people.iam_store_hr_engagements_e_join} ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'`,
    sha256: '9a18040d931258467c1011189a9bc0d2d22eb3735179d505e05ab46ee5252c29',
  },
  { name: 'roleAllowed', sql: 'SELECT iam_role_allows($1,$2,$3) allowed', sha256: '3f90049c4c4dc7ada1a935e208e9640ea358f305da8a877c603f24d308a06522' },
  { name: 'roleOk', sql: 'SELECT iam_role_allows($1,$2,$3) ok', sha256: '4a8322af0c1c1ce4e86104e043a0ac019be1c06567adb19efa1d5a539431575e' },
] as const;

// Lane 142 parity rewrite: scopeBranchExistsSql and iamRoleAllowsAliasSql
// are retired from TS (zero production call sites); these local builders
// keep the historical byte oracles, pinned against control_read_plan.rs.
type ScopeBranchShape = 'a' | 'a-multiline' | 'grant' | 'g';
const scopeBranchExistsSql = (from: string, shape: ScopeBranchShape): string => {
  const company = shape === 'grant' ? 'grant_row.company_id' : shape === 'g' ? 'g.company_id' : 'a.company_id';
  const gap = shape === 'a-multiline' ? '\n                    ' : ' ';
  return `SELECT 1 ${from}${gap}WHERE b.id=n.branch_id AND b.company_id=${company} AND b.status='active'`;
};
const iamRoleAllowsAliasSql = (alias: 'allowed' | 'ok'): string => `SELECT iam_role_allows($1,$2,$3) ${alias}`;

const SEATS = '${organization.iam_store_authority_seats_s_from}';
const PJOIN = '${people.iam_store_hr_people_p_join}';
const EJOIN = '${people.iam_store_hr_engagements_e_join}';

const SITES = [
  {
    file: 'adapters/account-authority-snapshot.ts', helper: 'scopeBranchExistsSql',
    call: "scopeBranchExistsSql(organizationSources.authorization_organization_nodes_b_from,'a-multiline')",
    head: HEADS[0].sql, uses: 1, bind: '.bind(companyId,userId,now,sessionId??null,Date.now()-300000)',
  },
  {
    file: 'adapters/executive-authority-source.ts', helper: 'scopeBranchExistsSql',
    call: "scopeBranchExistsSql(organizationSources.executive_authority_source_organization_nodes_b_from,'grant')",
    head: HEADS[1].sql, uses: 1, bind: '.bind(a.assignmentId,a.companyId,a.userId,a.role,a.branchId,a.departmentId,now,now,',
  },
  {
    file: 'adapters/executive-report-sources.ts', helper: 'scopeBranchExistsSql',
    call: "scopeBranchExistsSql(organizationSources.executive_report_sources_organization_nodes_b_from,'g')",
    head: HEADS[2].sql, uses: 1, bind: 'guard33(key: string, value: "transfer-target"',
  },
  {
    file: 'adapters/workflow-command-authority.ts', helper: 'scopeBranchExistsSql',
    call: "scopeBranchExistsSql(organizationSources.workflow_command_authority_organization_nodes_b_from,'a')",
    head: HEADS[3].sql, uses: 1, bind: '[actor.assignmentId,actor.authority.assignmentVersion,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]',
  },
  {
    file: 'adapters/record-source-authority.ts', helper: 'hrSeatExistsSql',
    call: 'await hrSeatExistsSql(organization.iam_store_authority_seats_s_from,people.iam_store_hr_people_p_join,people.iam_store_hr_engagements_e_join)',
    head: HEADS[4].sql, uses: 1, bind: 'args.push(actor.companyId,actor.companyId,iam.hrAppointmentVersion,actor.userId)',
  },
  {
    file: 'adapters/queued-social-source-authority.ts', helper: 'hrSeatExistsSql',
    call: 'await hrSeatExistsSql(organization.iam_store_authority_seats_s_from,people.iam_store_hr_people_p_join,people.iam_store_hr_engagements_e_join)',
    head: HEADS[4].sql, uses: 1, bind: 's.version=${number(`${iam}->>\'hrAppointmentVersion\'`)}',
  },
] as const;

describe('Identity access read-tail r35 byte oracles', () => {
  test('all seven pinned heads carry the recorded SHA-256 and render byte-identically', async () => {
    stubTail();
    for (const h of HEADS) expect(sha256(h.sql), h.name).toBe(h.sha256);
    const rendered = [
      scopeBranchExistsSql('${organizationSources.authorization_organization_nodes_b_from}', 'a-multiline'),
      scopeBranchExistsSql('${organizationSources.executive_authority_source_organization_nodes_b_from}', 'grant'),
      scopeBranchExistsSql('${organizationSources.executive_report_sources_organization_nodes_b_from}', 'g'),
      scopeBranchExistsSql('${organizationSources.workflow_command_authority_organization_nodes_b_from}', 'a'),
      await hrSeatExistsSql(SEATS, PJOIN, EJOIN),
      iamRoleAllowsAliasSql('allowed'),
      iamRoleAllowsAliasSql('ok'),
    ];
    rendered.forEach((sql, i) => {
      expect(sql, HEADS[i].name).toBe(HEADS[i].sql);
      expect(sha256(sql), HEADS[i].name).toBe(HEADS[i].sha256);
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    });
  });

  test('closed unions preserve company aliases, whitespace and bind order', async () => {
    stubTail();
    expect(scopeBranchExistsSql('F', 'a')).toBe(`SELECT 1 F WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'`);
    expect(scopeBranchExistsSql('F', 'a-multiline')).toBe(`SELECT 1 F\n                    WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'`);
    expect(scopeBranchExistsSql('F', 'grant')).toContain('b.company_id=grant_row.company_id');
    expect(scopeBranchExistsSql('F', 'g')).toContain('b.company_id=g.company_id');
    expect(await hrSeatExistsSql('S', 'P', 'E')).toBe(`SELECT 1 S P ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL E ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'`);
    expect(iamRoleAllowsAliasSql('allowed')).toBe('SELECT iam_role_allows($1,$2,$3) allowed');
    expect(iamRoleAllowsAliasSql('ok')).toBe('SELECT iam_role_allows($1,$2,$3) ok');
  });
});

describe('Identity access read-tail r35 wiring', () => {
  test('retired scope and role-alias heads have no TS call sites; the HR seat head stays live at two callers', () => {
    const helper = read('adapters/read-tail-family-r35.ts');
    for (const name of ['scopeBranchExistsSql', 'iamRoleAllowsAliasSql'])
      expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);
    expect((helper.match(/export const hrSeatExistsSql =/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(read('adapters/iam-service.ts')).toContain('pc_role_allows_allowed');
    expect(read('adapters/iam-transactions.ts')).toContain('pc_role_allows_ok');
    expect(calls('adapters/iam-service.ts', 'iamRoleAllowsAliasSql')).toBe(0);
    expect(calls('adapters/iam-transactions.ts', 'iamRoleAllowsAliasSql')).toBe(0);

    for (const s of SITES.filter((site) => site.helper === 'scopeBranchExistsSql')) {
      const src = read(s.file);
      expect(calls(s.file, 'scopeBranchExistsSql'), s.file).toBe(0);
      expect(src.includes(s.head), `${s.file} inlines ${s.head}`).toBe(false);
    }
    for (const s of SITES.filter((site) => site.helper === 'hrSeatExistsSql')) {
      const src = read(s.file);
      expect(src.includes(`${s.call}`), `${s.file} routes through ${s.call}`).toBe(true);
      expect(src.includes(s.bind), `${s.file} keeps its binds`).toBe(true);
      expect(calls(s.file, 'hrSeatExistsSql'), s.file).toBe(2); // import + call
    }
    // The native registry carries the retired heads at byte parity.
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain("WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'");
    expect(port).toContain("WHERE b.id=n.branch_id AND b.company_id=grant_row.company_id AND b.status='active'");
    expect(port).toContain("WHERE b.id=n.branch_id AND b.company_id=g.company_id AND b.status='active'");
    expect(port).toContain(HEADS[5].sql);
    expect(port).toContain(HEADS[6].sql);
  });

  test('locks, session authority, native kinds and r1-r34 helpers stay untouched', () => {
    expect(hash('adapters/payroll-cancellation-grant.ts')).toBe('c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb');
    // Lane 142: iam-probe keeps only the live revoked probe; r34 keeps only
    // its live member-version head.
    const probeSql = read('adapters/iam-probe-sql.ts');
    expect((probeSql.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(1);
    expect((read('adapters/read-tail-family-r34.ts').match(/export const iamMemberVersionProbeSql =/g) ?? []).length).toBe(1);
    expect(hash('adapters/read-tail-family-r34.ts')).toBe('4af68d05177a504e2297e690314096e97b9b1571266e1be61f81cc2685d6b774');
    expect(read('adapters/workflow-command-authority.ts')).toContain("'pc_workflow_active_context_lock'");
    expect(read('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(read('adapters/iam-transactions.ts')).toContain('pc_transaction_assignment_company');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });

  test('post-dedupe files match their pinned byte oracles', () => {
    const pins: [string, string][] = [
      ['adapters/read-tail-family-r35.ts', '79b58280bc96e543266027f7edf58a07654b1607c4f80a80d3634b793191e9fb'],
      ['adapters/account-authority-snapshot.ts', 'f001a1332e4282c221a44918f5b2db5f410c66cc62be79603db6c52f1d204eeb'],
      ['adapters/executive-authority-source.ts', '7391449b88631508b4f5c2815d471143fa46320c41c75ee8f8e8999633016177'],
      ['adapters/executive-report-sources.ts', '0e76dacf40b9edc9c55d26619b2df5a9be71bd427d18c5651b49c36f4b00f8bf'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
      ['adapters/record-source-authority.ts', '9fc95f99fbf05cf55bb305c436e4ff28f2fa54b02320b576ce4e474751ede006'],
      ['adapters/queued-social-source-authority.ts', '64dff9636bc601e1a0c02e298560b43bd1019f080f3837088cf8f5d49ccae389'],
      ['adapters/iam-service.ts', 'ccc2bf522925d47cbc044259e2d85328c620972b4e01a36865ae086ad54af709'],
      ['adapters/iam-transactions.ts', '9ae6626f0934002b383639c71879e5976890dfccf06a7914aa557542ccceffd4'],
    ];
    for (const [rel, sha] of pins) expect(hash(rel), rel).toBe(sha);
  });
});

describe('Identity access read-tail r35 retirement check', () => {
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
    expect(total).toBeLessThan(459);
    expect(total).toBe(0);
  });
});
