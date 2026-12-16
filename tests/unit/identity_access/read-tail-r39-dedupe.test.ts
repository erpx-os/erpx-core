import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { identitySnapshotSources as peoplepayrollSnapshotSources } from '@erpx/people-payroll-server/public/identity-snapshot-sources';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// The r39 statement moved to the People Payroll owner registry; the native
// text is read back here so the pre-migration literal stays a live oracle.
const normalise = (value: string) => value.replace(/\s+/g, ' ').trim();
const nativeSql = (name: string) => {
  const match = readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/native_read_sql.rs'), 'utf8')
    .match(new RegExp(`const SQL_${name}: &str = "((?:[^"\\\\]|\\\\.)*)"`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1].replaceAll('\\"', '"').replaceAll('\\\\', '\\');
};

// Verbatim pre-r39 heads captured from HEAD. These SHA-256 values are
// byte-identity oracles only, never live query sources. The ${...} fragments
// in FULL are literal interpolation text carried into the rendered statement,
// not real interpolations.
const PLAIN = `SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE m.company_id=c.company_id AND m.person_id=c.person_id AND m.status='active'`;
const TAIL = " AND NOT EXISTS(SELECT 1 FROM people_directory_operations o WHERE o.company_id=c.company_id AND o.connection_id=i.connection_id AND o.status='completed' AND o.result->>'verified'='true' AND o.definition->'action'->>'kind'='account.disable' AND o.definition->'action'->>'caseId'=c.id AND o.definition->'action'->>'objectId'=i.external_id)";
const PROBE = `${PLAIN}${TAIL}`;

const HEADS = [
  { name: 'verified-lifecycle-account-plain', sql: PLAIN, sha256: '95090f098ca212563efd37aaa0da62cf4361ceb9a987d791dcb32d654da53b53' },
  { name: 'verified-lifecycle-account-disable-probe', sql: PROBE, sha256: '41cc40fa6b03f2e4678134252fa07ac8bb3b7be2562e87a67198ef6551cd3acc' },
] as const;

// Full pre-dedupe statement, reconstructed from the same head oracles. It is
// no longer a live query source: the statement moved to the People Payroll
// owner registry, and the test below expands the retired fragments and
// compares the result with the native SQL at byte parity.
const FULL = `SELECT \${caseColumns},CASE WHEN NOT EXISTS(${PLAIN}) THEN 'not_required' WHEN NOT EXISTS(${PROBE}) THEN 'verified' ELSE 'pending' END AS "directoryStatus" \${peoplepayrollSources.people_lifecycle_facts_people_lifecycle_cases_c_from} \${peoplepayrollSources.people_lifecycle_facts_hr_engagements_e_join} ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.company_id=? AND e.worker_type='employee' AND (?::text IS NULL OR e.branch_id=?) AND (?::text IS NULL OR e.department_id=?) ORDER BY c.updated_at DESC,c.id`;
const FULL_SHA = '663f161a6654d056e56a1e4a1bbddb21cb875bf0de3f90e003717f204e5e5c50';
const CASE_COLUMNS_RESTRICTED = "c.id,c.company_id,c.person_id,c.engagement_id,c.kind,c.status,c.version,c.effective_at,c.package_id,c.package_revision,c.updated_at,CASE WHEN c.last_error IS NOT NULL THEN 'Preparation needs attention' ELSE NULL END AS last_error";

describe('Identity access read-tail r39 byte oracles', () => {
  test('both pinned heads carry the recorded SHA-256 and live in the People Payroll registry', () => {
    // Lane 142 parity rewrite: the TS renderer is retired; the native
    // People Payroll registry statements own both heads at byte parity.
    for (const h of HEADS) expect(sha256(h.sql), h.name).toBe(h.sha256);
    for (const h of HEADS) {
      expect(h.sql, h.name).toContain('SELECT 1 FROM iam_identities i JOIN iam_members m');
      expect(h.sql, h.name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|iam_role_allows|iam_assignment_active|iam_principal_active/i);
    }
    for (const kind of ['IAM_LIFECYCLE_CASES_HR', 'IAM_LIFECYCLE_CASES_RESTRICTED']) {
      const sql = nativeSql(kind);
      expect(sql, kind).toContain(PLAIN);
      expect(sql, kind).toContain(PROBE);
    }
  });

  test('closed union preserves the plain/disable-probe gap and bind-free head', () => {
    expect(PROBE.startsWith(PLAIN)).toBe(true);
    expect(PROBE.slice(PLAIN.length)).toBe(TAIL);
    expect(PLAIN).not.toBe(PROBE);
    expect((PLAIN.match(/SELECT /g) ?? []).length).toBe(1);
    expect((PROBE.match(/SELECT /g) ?? []).length).toBe(2);
    expect(PLAIN).toContain("m.person_id=c.person_id AND m.status='active'");
    expect(PROBE).toContain("o.definition->'action'->>'objectId'=i.external_id)");
  });

  test('the pre-dedupe statement moved to the People Payroll owner registry at byte parity', () => {
    expect(sha256(FULL)).toBe(FULL_SHA);
    const sources = peoplepayrollSnapshotSources();
    const expanded = FULL
      .replace('${peoplepayrollSources.people_lifecycle_facts_people_lifecycle_cases_c_from}', sources.people_lifecycle_facts_people_lifecycle_cases_c_from)
      .replace('${peoplepayrollSources.people_lifecycle_facts_hr_engagements_e_join}', sources.people_lifecycle_facts_hr_engagements_e_join);
    const plf = readAbsent('adapters/people-lifecycle-facts.ts');
    expect(plf).not.toContain('verifiedLifecycleAccountSql');
    expect(plf).not.toContain('people_lifecycle_facts_people_lifecycle_cases_c_from');
    expect(plf).toContain('identityLifecycleCases<LifecycleCase | LifecycleCaseStatus>(database, companyId, branchId, branchId2, departmentId, departmentId2, hrView)');
    expect(normalise(nativeSql('IAM_LIFECYCLE_CASES_HR'))).toBe(normalise(expanded.replace('${caseColumns}', 'c.*')));
    expect(normalise(nativeSql('IAM_LIFECYCLE_CASES_RESTRICTED'))).toBe(normalise(expanded.replace('${caseColumns}', CASE_COLUMNS_RESTRICTED)));
  });
});

describe('Identity access read-tail r39 wiring', () => {
  test('the owner-local helper is retired from Identity Access and the native kinds own both heads', () => {
    const helper = readAbsent('adapters/read-tail-family-r39.ts');
    expect((helper.match(/export const verifiedLifecycleAccountSql =/g) ?? []).length).toBe(0);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);

    const plf = readAbsent('adapters/people-lifecycle-facts.ts');
    // The r39 heads left this module for the People Payroll owner registry;
    // the caller now names the producer port instead of the retired builder.
    expect((plf.match(/\bverifiedLifecycleAccountSql\(/g) ?? []).length).toBe(0);
    expect(plf).not.toContain("from './read-tail-family-r39'");
    expect(plf).toContain("identityLifecycleCases,identityLifecycleClearanceOwners,identityLifecycleLinkedAccounts,identityLifecyclePreparation} from '@erpx/people-payroll-server/public/iam-subject-facts'");
    expect(plf.includes(PLAIN)).toBe(false);
    expect(plf.includes(PROBE)).toBe(false);
    for (const kind of ['IAM_LIFECYCLE_CASES_HR', 'IAM_LIFECYCLE_CASES_RESTRICTED']) {
      const sql = nativeSql(kind);
      expect(sql, kind).toContain(PLAIN);
      expect(sql, kind).toContain(PROBE);
    }
  });

  test('locks, authority evaluation, native routes and r1-r38 helpers stay untouched', () => {
    const pins: [string, string][] = [
      ['adapters/people-lifecycle-facts.ts', '4a1a6aa36138a8aa015c5aba8f6419d58b1d47a3e311b29e3ba567bdf4b0a99e'],
      ['adapters/read-tail-family-r36.ts', '29af87f1031fa4c547ccfb26f0d2deaeecf4ed71ad3b12e2e551de829312944e'],
      ['adapters/payroll-cancellation-grant.ts', 'c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb'],
      ['adapters/native-session.ts', '92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02'],
      ['adapters/product-sso-store.ts', '730f044ac221e697ac532776efe511067c77216ab969956ce9457c1d05d83182'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));

    for (const [rel, name] of [
      ['adapters/read-tail-family-r38.ts', 'companyAuthorityProbeSql'],
      ['adapters/read-tail-family-r39.ts', 'verifiedLifecycleAccountSql'],
      ['adapters/read-tail-family-r29.ts', 'assignmentActiveProbeSql'],
      ['adapters/read-tail-family-r34.ts', 'workflowRoleNodeProbeSql'],
      ['adapters/read-tail-family-r35.ts', 'scopeBranchExistsSql'],
    ] as const) expect((readAbsent(rel).match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, rel).toBe(0);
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
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_ATTACHMENT_READ_LOCKS: &str = "LOCK TABLE iam_reviews,iam_migrations,iam_connections,iam_connection_previews,iam_mappings,iam_audit IN SHARE ROW EXCLUSIVE MODE";');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access read-tail r39 retirement check', () => {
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
    expect(total).toBeLessThan(442);
    expect(total).toBe(0);
  });
});
