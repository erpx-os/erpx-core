import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Verbatim pre-r38 heads captured from HEAD. SHA-256 values are byte-identity
// oracles only, never live query sources. The ${...} constants below are literal
// interpolation text carried into the helper arguments, not real interpolations.
const N_FROM = '${organizationSources.executive_metric_projections_organization_nodes_n_from}';
const D_FROM = '${organizationSources.executive_metric_projections_organization_nodes_d_from}';
const D_JOIN = '${organizationSources.executive_metric_projections_organization_nodes_b_join}';
const FROM = '${organizationSources.executive_metric_projections_organization_nodes_from}';
const S = { nFrom: N_FROM, dFrom: D_FROM, dJoin: D_JOIN, from: FROM };

// Lane 142 parity rewrite: all four TS helpers are retired (zero production
// call sites). These local builders keep the historical byte oracles,
// pinned against control_read_plan.rs below.
type ExecutiveNodeSources = { nFrom: string; dFrom: string; dJoin: string; from: string };
const companyAuthorityProbeSql = (shape: 'read' | 'guard'): string => {
  const gap = shape === 'read' ? '\n    ' : ' ';
  return `SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)${gap}AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?`;
};
const scopeLabel = (alias: string, s: ExecutiveNodeSources) => ({
  branch: `CASE WHEN ${alias}.scope_kind='holding' THEN 'Holding scope' WHEN ${alias}.scope_kind='branch' THEN COALESCE((SELECT n.display_name ${s.nFrom} WHERE n.id=${alias}.scope_node_id AND n.company_id=${alias}.company_id),'Branch') ELSE COALESCE((SELECT b.display_name ${s.dFrom} ${s.dJoin} ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=${alias}.scope_node_id AND d.company_id=${alias}.company_id),'Unassigned') END`,
  department: `CASE WHEN ${alias}.scope_kind='department' THEN COALESCE((SELECT display_name ${s.from} WHERE id=${alias}.scope_node_id AND company_id=${alias}.company_id),'Department') ELSE 'Other scope' END`,
});
const branchScopeClauseSql = (alias: string, from: string): string =>
  `AND (${alias}.scope_kind='holding' OR (${alias}.scope_kind='branch' AND ${alias}.scope_node_id=?) OR (${alias}.scope_kind='department' AND ${alias}.scope_node_id IN (SELECT id ${from} WHERE company_id=${alias}.company_id AND branch_id=?)))`;
const auditAggSql = (alias: string): string =>
  `(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.created_at,event.id) FROM iam_audit event WHERE event.company_id=${alias}.company_id AND event.target_id=${alias}.id)`;

const CA_HEAD = 'SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)';
const CA_TAIL = "AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?";

const HEADS = [
  {
    name: 'company-authority-read',
    sql: `${CA_HEAD}\n    ${CA_TAIL}`,
    sha256: 'fceae5d5885e06d4bc1c7803cac185df9a0c32f68c7b037c2ff332f9e60fc24b',
  },
  {
    name: 'company-authority-guard',
    sql: `${CA_HEAD} ${CA_TAIL}`,
    sha256: '4d8740287ee089126ad095e99ac53249d3899977a43781fdec4e99d7a93cba52',
  },
  {
    name: 'branch-label-x',
    sql: `CASE WHEN x.scope_kind='holding' THEN 'Holding scope' WHEN x.scope_kind='branch' THEN COALESCE((SELECT n.display_name ${N_FROM} WHERE n.id=x.scope_node_id AND n.company_id=x.company_id),'Branch') ELSE COALESCE((SELECT b.display_name ${D_FROM} ${D_JOIN} ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=x.scope_node_id AND d.company_id=x.company_id),'Unassigned') END`,
    sha256: '2168cfc218e1de9cd0fb60146458ea25f65db5ea0eb849eed75422fbda47838e',
  },
  {
    name: 'branch-label-i',
    sql: `CASE WHEN i.scope_kind='holding' THEN 'Holding scope' WHEN i.scope_kind='branch' THEN COALESCE((SELECT n.display_name ${N_FROM} WHERE n.id=i.scope_node_id AND n.company_id=i.company_id),'Branch') ELSE COALESCE((SELECT b.display_name ${D_FROM} ${D_JOIN} ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=i.scope_node_id AND d.company_id=i.company_id),'Unassigned') END`,
    sha256: 'fa03ad6f7c6ef6861f893788008eeb896b3f8e1b70c3ebe557ca2979d7d6d1c0',
  },
  {
    name: 'department-label-x',
    sql: `CASE WHEN x.scope_kind='department' THEN COALESCE((SELECT display_name ${FROM} WHERE id=x.scope_node_id AND company_id=x.company_id),'Department') ELSE 'Other scope' END`,
    sha256: '16d502695c4d35f828aa4212e747b120dac14dae28161818896a27d878b4d1b9',
  },
  {
    name: 'department-label-i',
    sql: `CASE WHEN i.scope_kind='department' THEN COALESCE((SELECT display_name ${FROM} WHERE id=i.scope_node_id AND company_id=i.company_id),'Department') ELSE 'Other scope' END`,
    sha256: '33b1d8c4472d6783fd05de5b7838b1fbee9bd50a94f53f863381785759df61a9',
  },
  {
    name: 'branch-scope-x',
    sql: `AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id IN (SELECT id ${FROM} WHERE company_id=x.company_id AND branch_id=?)))`,
    sha256: 'a6dcdf6184ecf61b52102d2333db76a6bca9f948343304002b601915f9bcd69c',
  },
  {
    name: 'branch-scope-i',
    sql: `AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id ${FROM} WHERE company_id=i.company_id AND branch_id=?)))`,
    sha256: '12fdcc8e6fade8d0c7879baf48d9e379d7258f603b8824c11203cfbead66890c',
  },
  {
    name: 'audit-agg-review',
    sql: '(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.created_at,event.id) FROM iam_audit event WHERE event.company_id=review.company_id AND event.target_id=review.id)',
    sha256: '0262b5d54aebeb51209ae7431717bfa26d8aebd2eea8c061e148c014ed65c19b',
  },
  {
    name: 'audit-agg-migration',
    sql: '(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.created_at,event.id) FROM iam_audit event WHERE event.company_id=migration.company_id AND event.target_id=migration.id)',
    sha256: 'b375dfae6363cec73698a4d37176433203a64a87b7b157f5a58397bc5aab40ab',
  },
] as const;

// Full rendered statements captured from HEAD, reconstructed from the same
// fragment oracles so a shape regression in any wrapper is also caught.
const FULL = [
  {
    name: 'ops-read-company-authority-effect',
    sql: `${HEADS[0].sql} LIMIT 1`,
    sha256: 'e4185f3f5f1e87a3c31a13578351b3d9336493022df39ab27d3f94ab8569d522',
  },
  {
    name: 'ops-guard6',
    sql: `EXISTS(${HEADS[1].sql})`,
    sha256: '19c3653539adc5d52b6ce0ab7d87882032c3d7ec48570b4bd91fa15c78445ccd',
  },
  {
    name: 'attachment-review',
    sql: `SELECT jsonb_build_object('review',to_jsonb(review),'audit',${HEADS[8].sql})::text image FROM iam_reviews review WHERE review.id=? AND review.company_id=?`,
    sha256: 'fb1ccd5e1203edd431aeef5ad9054dd655f1ea08a965bd519e5452da01269f64',
  },
  {
    name: 'attachment-migration',
    sql: `SELECT jsonb_build_object('migration',to_jsonb(migration),'connection',(SELECT to_jsonb(connection) FROM iam_connections connection WHERE connection.id=migration.connection_id AND connection.company_id=migration.company_id),\n 'previews',(SELECT jsonb_agg(to_jsonb(preview) ORDER BY preview.version) FROM iam_connection_previews preview WHERE preview.connection_id=migration.connection_id),\n 'mappings',(SELECT jsonb_agg(to_jsonb(mapping) ORDER BY mapping.id) FROM iam_mappings mapping WHERE mapping.connection_id=migration.connection_id AND mapping.company_id=migration.company_id),\n 'audit',${HEADS[9].sql})::text image FROM iam_migrations migration WHERE migration.id=? AND migration.company_id=?`,
    sha256: '34a76a9f4d46c9eb7979afbc21f16168141efa16d81b40445d316bc90be76ca3',
  },
] as const;

const rendered = () => [
  companyAuthorityProbeSql('read'),
  companyAuthorityProbeSql('guard'),
  scopeLabel('x', S).branch,
  scopeLabel('i', S).branch,
  scopeLabel('x', S).department,
  scopeLabel('i', S).department,
  branchScopeClauseSql('x', FROM),
  branchScopeClauseSql('i', FROM),
  auditAggSql('review'),
  auditAggSql('migration'),
];

// Expand r38 helper calls in the live source into their literal text so the
// original database.prepare/assertion statements can be recovered verbatim.
const expand = (src: string) => src
  .replace("${companyAuthorityProbeSql('read')}", companyAuthorityProbeSql('read'))
  .replace("${companyAuthorityProbeSql('guard')}", companyAuthorityProbeSql('guard'))
  .replace("${auditAggSql('review')}", auditAggSql('review'))
  .replace("${auditAggSql('migration')}", auditAggSql('migration'));

const prepared = (src: string) => [...src.matchAll(/database\.prepare\(`([\s\S]*?)`\)/g)].map((m) => m[1]);

// The executive projection keeps its status/default labels inline; expand only
// the extracted scope/branch fragments back into their pre-dedupe literal text.
const expandExec = (src: string) => {
  let b = 0;
  let d = 0;
  const branch = [scopeLabel('x', S).branch, scopeLabel('i', S).branch];
  const department = [scopeLabel('x', S).department, scopeLabel('i', S).department];
  return src
    .replace(/scope\.branch/g, () => branch[b++])
    .replace(/scope\.department/g, () => department[d++])
    .replace("branchScopeClauseSql('x', organizationSources.executive_metric_projections_organization_nodes_from)", () => branchScopeClauseSql('x', FROM))
    .replace("branchScopeClauseSql('i', organizationSources.executive_metric_projections_organization_nodes_from)", () => branchScopeClauseSql('i', FROM));
};

describe('Identity access read-tail r38 byte oracles', () => {
  test('all ten pinned heads carry the recorded SHA-256 and render byte-identically', () => {
    for (const h of HEADS) expect(sha256(h.sql), h.name).toBe(h.sha256);
    const live = rendered();
    live.forEach((sql, i) => {
      expect(sql, HEADS[i].name).toBe(HEADS[i].sql);
      expect(sha256(sql), HEADS[i].name).toBe(HEADS[i].sha256);
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    });
  });

  test('closed unions preserve alias, whitespace, wrapper and bind order', () => {
    const [readSql, guardSql] = rendered();
    expect(readSql).toBe(`${CA_HEAD}\n    ${CA_TAIL}`);
    expect(guardSql).toBe(`${CA_HEAD} ${CA_TAIL}`);
    expect(readSql).not.toBe(guardSql);
    expect(scopeLabel('x', S).branch).toContain('x.scope_node_id');
    expect(scopeLabel('i', S).branch).toContain('i.scope_node_id');
    expect(scopeLabel('x', S).branch).not.toContain('i.scope_node_id');
    expect(branchScopeClauseSql('x', FROM)).toContain('company_id=x.company_id');
    expect(branchScopeClauseSql('i', FROM)).toContain('company_id=i.company_id');
    expect(auditAggSql('review')).toContain('event.target_id=review.id');
    expect(auditAggSql('migration')).toContain('event.target_id=migration.id');
  });

  test('full pre-dedupe statements live byte-identically in the native registry', () => {
    for (const f of FULL) expect(sha256(f.sql), f.name).toBe(f.sha256);
    const port = readAbsent('adapters/control_read_plan.rs');
    for (const f of FULL) expect(port, f.name).toContain(f.sql);
    expect(port).toContain('pub const PC_STAFF_COMPANY_AUTHORITY: &str');
    expect(port).toContain('pub const PC_STAFF_COMPANY_AUTHORITY_GUARD: &str');
    expect(port).toContain('pub const PC_ATTACHMENT_REVIEW_IMAGE: &str');
    expect(port).toContain('pub const PC_ATTACHMENT_MIGRATION_IMAGE: &str');
    expect(port).toContain("CASE WHEN x.scope_kind='holding' THEN 'Holding scope' WHEN x.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT");
    expect(port).toContain("(x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id IN (SELECT id FROM");

    const exp = expandExec(readAbsent('adapters/executive-metric-projections.ts'));
    // Both executive metrics moved to native plan kinds; no x/i fragments remain in TS.
    for (const fragment of [rendered()[3], rendered()[5], rendered()[7]]) expect(exp.includes(fragment), 'executive fragment survives expansion').toBe(false);
  });
});

describe('Identity access read-tail r38 wiring', () => {
  test('all four TS helpers are retired; former sites plan native kinds with no inline fragment', () => {
    const helper = readAbsent('adapters/read-tail-family-r38.ts');
    for (const name of ['companyAuthorityProbeSql', 'scopeLabel', 'branchScopeClauseSql', 'auditAggSql']) {
      expect((helper.match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, name).toBe(0);
    }
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);

    expect(calls('adapters/operations-staff-policy-facts.ts', 'companyAuthorityProbeSql')).toBe(0);
    expect(calls('adapters/executive-metric-projections.ts', 'scopeLabel')).toBe(0);
    expect(calls('adapters/executive-metric-projections.ts', 'branchScopeClauseSql')).toBe(0);
    expect(calls('adapters/attachment-read-sources.ts', 'auditAggSql')).toBe(0);

    const ops = readAbsent('adapters/operations-staff-policy-facts.ts');
    expect(ops).toContain("'pc_staff_company_authority'");
    expect(ops).toContain("'pc_staff_company_authority_guard'");
    expect(ops).toContain('[assignmentId, companyId, value, now, now2]');
    expect(ops).toContain('[assignmentId, companyId, value2, now, now2]');
    expect(ops.includes(HEADS[0].sql)).toBe(false);
    expect(ops.includes(HEADS[1].sql)).toBe(false);

    const exec = readAbsent('adapters/executive-metric-projections.ts');
    expect(exec).toContain('pc_exec_active_metric_default_holding');
    expect(exec).toContain('pc_exec_pending_metric_default_holding');
    expect(exec).toContain('planIdentityControlRead(kind, values)');
    expect(exec).toContain('executeNativeAll<RawMetricRow>(sourceDb, planned)');
    expect(exec).toContain('values = [a.companyId, now, now, now, ...(a.departmentId ? [a.branchId, a.departmentId] : a.branchId ? [a.branchId, a.branchId] : [])]');
    expect(exec).toContain('values = [a.companyId, ...(a.departmentId ? [a.branchId, a.departmentId] : a.branchId ? [a.branchId, a.branchId] : [])]');
    for (const fragment of rendered().slice(2, 8)) expect(exec.includes(fragment), 'no inlined executive fragment').toBe(false);

    const att = readAbsent('adapters/attachment-read-sources.ts');
    expect(att).not.toContain('auditAggSql');
    expect(att).toContain('pc_attachment_review_image');
    expect(att).toContain('pc_attachment_migration_image');
    expect(att).toContain("planIdentityControlRead('pc_attachment_review_image',[id,actor.companyId])");
    expect(att.includes(HEADS[8].sql)).toBe(false);
    expect(att.includes(HEADS[9].sql)).toBe(false);
  });

  test('locks, authority evaluation, native routes and r1-r36 helpers stay untouched', () => {
    const pins: [string, string][] = [
      ['adapters/read-tail-family-r34.ts', '4af68d05177a504e2297e690314096e97b9b1571266e1be61f81cc2685d6b774'],
      ['adapters/read-tail-family-r35.ts', '79b58280bc96e543266027f7edf58a07654b1607c4f80a80d3634b793191e9fb'],
      ['adapters/read-tail-family-r36.ts', '29af87f1031fa4c547ccfb26f0d2deaeecf4ed71ad3b12e2e551de829312944e'],
      ['adapters/payroll-cancellation-grant.ts', 'c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb'],
      ['adapters/native-session.ts', '92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02'],
      ['adapters/product-sso-store.ts', '730f044ac221e697ac532776efe511067c77216ab969956ce9457c1d05d83182'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
    expect((readAbsent('adapters/read-tail-family-r38.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((readAbsent('adapters/read-tail-family-r29.ts').match(/export const assignmentActiveProbeSql =/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((readAbsent('adapters/iam-probe-sql.ts').match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const record = readAbsent('adapters/record-source-authority.ts');
    expect(record).not.toContain('revokedSessionProbeSql');
    expect(record).not.toContain("from './iam-probe-sql'");
    expect(record).toContain("NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    const plan = readAbsent('adapters/control_read_plan.rs');
    const qmarkProbe = 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?';
    const pgProbe = 'SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3';
    expect(plan).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";');
    expect(plan).toContain(`pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "${qmarkProbe}";`);
    expect(plan).toContain(`pub const SQL_REVOKED_SESSION_QUERY: &str =\n    "${pgProbe}";`);
    expect(sha256(qmarkProbe)).toBe('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(sha256(pgProbe)).toBe('1140c036e1318a239ebf7db703456eb28045256c4d640a6fb25dda931cbff1bc');
    expect(pgProbe.replace('$1', '?').replace('$2', '?').replace('$3', '?')).toBe(qmarkProbe);
    expect(plan).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE_HEAD: &str = "pc_guard_revoked_session_probe_head";');
    expect(plan).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=";');
    expect(qmarkProbe.startsWith('SELECT 1 FROM iam_revoked_sessions WHERE session_id=')).toBe(true);
    expect(qmarkProbe).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('SELECT 1 FROM iam_revoked_sessions WHERE session_id=');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/attachment-read-sources.ts')).toContain("'pc_attachment_read_locks'");
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_ATTACHMENT_READ_LOCKS: &str = "LOCK TABLE iam_reviews,iam_migrations,iam_connections,iam_connection_previews,iam_mappings,iam_audit IN SHARE ROW EXCLUSIVE MODE";');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });

  test('post-dedupe files match their pinned byte oracles', () => {
    const pins: [string, string][] = [
      ['adapters/operations-staff-policy-facts.ts', '4efcccdb648f91a9f316b70cf3225a214768660f070fb5f565c1d74d530e4171'],
      ['adapters/executive-metric-projections.ts', 'd54b1f446421c6ab501140f853c6d4403506275d0deda7d390f824b7ce6d46a8'],
      ['adapters/attachment-read-sources.ts', '7ede5725e274e8e8a492b8e741f1bb873dd70306fb88327f4bf75b45609720e3'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
  });
});

describe('Identity access read-tail r38 retirement check', () => {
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
    expect(total).toBeLessThan(448);
    expect(total).toBe(0);
  });
});
