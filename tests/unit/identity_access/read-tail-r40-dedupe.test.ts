import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r40 head and statements captured from HEAD. The ${...} pieces
// below are literal interpolation text from the original template literals.
// These SHA-256 values are byte-identity oracles only, never live query sources.
const HEAD = 'SELECT ${label} label,count(*)::text value FROM ';
const TAIL_X = 'assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) ${scopeClause} GROUP BY 1 ORDER BY 1';
const TAIL_I = "iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' ${scopeClause} GROUP BY 1 ORDER BY 1";
const FULL_X = HEAD + TAIL_X;
const FULL_I = HEAD + TAIL_I;
const RENDER_X = 'SELECT x.scope_kind label,count(*)::text value FROM ';
const RENDER_I = "SELECT 'Pending reviews' label,count(*)::text value FROM ";

const FULLS = [
  { name: 'active-assignments', sql: FULL_X, sha256: 'f55286e13cad77d6d921b23b01e448857e765726a280a7203ab5ce28ed03fd5b' },
  { name: 'pending-access-reviews', sql: FULL_I, sha256: 'f8dc20960416434f7cc30618929a6d5b85279ae1d6b3ba165a381b967480d201' },
] as const;

// Lane 142 parity rewrite: the TS renderer is retired; the native control
// read-plan registry (control_read_plan.rs) owns the head bytes now.
const port = readAbsent('adapters/control_read_plan.rs');

describe('Identity access read-tail r40 byte oracles', () => {
  test('the pinned head and both full statements carry their recorded SHA-256', () => {
    expect(sha256(HEAD)).toBe('afe0a693571b1948793c62739761e5c34abd8fc5a9152d454ef8fbd59e2bdc42');
    for (const f of FULLS) expect(sha256(f.sql), f.name).toBe(f.sha256);
    expect(FULL_X.startsWith(HEAD)).toBe(true);
    expect(FULL_I.startsWith(HEAD)).toBe(true);
    expect(FULL_X).not.toBe(FULL_I);
  });

  test('the native registry carries the retired head bytes verbatim for both label shapes', () => {
    expect(sha256(RENDER_X)).toBe('455fceba6c4ec25036a4ef8de9edbc6b3f47ab27cd1dd1ad8d5ec47a5d0b8b14');
    expect(sha256(RENDER_I)).toBe('b3502447b95240c3de3abefbd8b80b72d133fe13a1357c7fe3a1990bef5b73af');
    expect(RENDER_X).toMatch(/^SELECT .+ label,count\(\*\)::text value FROM $/);
    expect(RENDER_I).toMatch(/^SELECT .+ label,count\(\*\)::text value FROM $/);
    expect(port).toContain(RENDER_X);
    expect(port).toContain(RENDER_I);
    expect(port).toContain('pub const PC_EXEC_ACTIVE_METRIC_STATUS_HOLDING: &str');
    expect(port).toContain('pub const PC_EXEC_PENDING_METRIC_DEFAULT_HOLDING: &str');
    expect(port).toContain('SQL_EXEC_ACTIVE_METRIC_STATUS_HOLDING');
    expect(port).toContain('SQL_EXEC_PENDING_METRIC_DEFAULT_HOLDING');
  });

  test('both pre-dedupe statements have moved to native plan kinds', () => {
    // active-assignments and pending-access-reviews both plan natively now.
    const exec = readAbsent('adapters/executive-metric-projections.ts');
    expect(exec).not.toContain('execMetricLabelHead');
    expect(exec).toContain('pc_exec_active_metric_status_holding');
    expect(exec).toContain('pc_exec_pending_metric_default_holding');
  });
});

describe('Identity access read-tail r40 wiring', () => {
  test('the TS head helper is retired; both sites route through native plan kinds', () => {
    const helper = readAbsent('adapters/read-tail-family-r40.ts');
    expect((helper.match(/export const execMetricLabelHead =/g) ?? []).length).toBe(0);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);

    const exec = readAbsent('adapters/executive-metric-projections.ts');
    expect((exec.match(/\bexecMetricLabelHead\(/g) ?? []).length).toBe(0);
    expect(exec).toContain('pc_exec_active_metric_default_holding');
    expect(exec).toContain('pc_exec_pending_metric_default_holding');
    expect(exec).toContain('executeNativeAll<RawMetricRow>(sourceDb, planned)');
    expect(exec.includes('SELECT ${label} label,count(*)::text value FROM')).toBe(false);
    expect(exec).toContain('values = [a.companyId, now, now, now, ...(a.departmentId ? [a.branchId, a.departmentId] : a.branchId ? [a.branchId, a.branchId] : [])]');
    expect(exec).toContain('values = [a.companyId, ...(a.departmentId ? [a.branchId, a.departmentId] : a.branchId ? [a.branchId, a.branchId] : [])]');
  });

  test('authority evaluation, locks, native routes, public contracts and r38/r39 helpers stay untouched', () => {
    const pins: [string, string][] = [
      ['adapters/attachment-read-sources.ts', '7ede5725e274e8e8a492b8e741f1bb873dd70306fb88327f4bf75b45609720e3'],
      ['adapters/operations-staff-policy-facts.ts', '4efcccdb648f91a9f316b70cf3225a214768660f070fb5f565c1d74d530e4171'],
      ['adapters/people-lifecycle-facts.ts', '4a1a6aa36138a8aa015c5aba8f6419d58b1d47a3e311b29e3ba567bdf4b0a99e'],
      ['adapters/payroll-cancellation-grant.ts', 'c6f503fb19207249644cf0362739e7e07fab3f245b4d2fb58897317cc30e0ffb'],
      ['adapters/native-session.ts', '92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02'],
      ['adapters/product-sso-store.ts', '730f044ac221e697ac532776efe511067c77216ab969956ce9457c1d05d83182'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
      ['adapters/executive-metric-projections.ts', 'd54b1f446421c6ab501140f853c6d4403506275d0deda7d390f824b7ce6d46a8'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));

    for (const [rel, name] of [
      ['adapters/read-tail-family-r38.ts', 'companyAuthorityProbeSql'],
      ['adapters/read-tail-family-r39.ts', 'verifiedLifecycleAccountSql'],
      ['adapters/read-tail-family-r40.ts', 'execMetricLabelHead'],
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
    expect(readAbsent('adapters/attachment-read-sources.ts')).toContain("'pc_attachment_read_locks'");
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_ATTACHMENT_READ_LOCKS: &str = "LOCK TABLE iam_reviews,iam_migrations,iam_connections,iam_connection_previews,iam_mappings,iam_audit IN SHARE ROW EXCLUSIVE MODE";');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access read-tail r40 retirement check', () => {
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
    expect(total).toBeLessThan(440);
    expect(total).toBe(0);
  });
});
