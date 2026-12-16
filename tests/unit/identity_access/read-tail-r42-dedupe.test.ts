import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const placeholders = (s: string) => (s.match(/\$\d+|\?/g) ?? []).length;
const calls = (rel: string) => (readAbsent(rel).match(/\bjsonbArrayHeadSql\(/g) ?? []).length;

// Verbatim pre-r42 head and sub-statements captured from HEAD. The ${...} shape
// is the literal interpolation text carried through the helper call. These
// SHA-256 values are byte-identity oracles only, never live query sources.
const HEAD = 'SELECT 1 FROM jsonb_array_elements(';
const RULE_EXPR = "definition->'rule'->'conditions'";
const DECISIONS_EXPR = "COALESCE(r.approval_json::jsonb -> 'decisions','[]')";
const PTA_STATEMENT =
  "SELECT 1 FROM um_groups WHERE company_id=$1 AND NOT (definition->>'archived')::boolean AND EXISTS(" +
  HEAD + RULE_EXPR + ") x WHERE x->>'field'=$2)";
const REC_FRAGMENT = HEAD + DECISIONS_EXPR + ") decision WHERE decision ->> 'userId'=?";

const ORACLES = [
  { name: 'jsonb array EXISTS head', sql: HEAD, bytes: 35, binds: 0, sha: '45f20dc72edb4a1dcd9cdd78f3a6d6b982aa3db3937e84033636ac18d286dc22' },
  { name: 'people-template groupReferences statement', sql: PTA_STATEMENT, bytes: 190, binds: 2, sha: '5ae2987e3ed8e9d9d67b77ac23f7fabbdb5d6b5499560f7617ad18bf9b1364e2' },
  { name: 'employee-request decisions EXISTS fragment', sql: REC_FRAGMENT, bytes: 127, binds: 1, sha: 'b9eb94f5b62326a400d2bc932bfa822789607946777317acfe625f7ee1d1ea10' },
] as const;

const RENDER_RULE = HEAD + RULE_EXPR + ')';
const RENDER_DECISIONS = HEAD + DECISIONS_EXPR + ')';

// Lane 142 parity rewrite: the TS head helper is retired. The decisions
// fragment lives in the native registry statement for PC_EMPLOYEE_REQUEST_LIST
// and the rule fragment in user_management_postgres.rs (native lane 12 owner).
const port = readAbsent('adapters/control_read_plan.rs');
const userMgmt = readAbsent('adapters/user_management_postgres.rs');

describe('Identity access read-tail r42 byte oracles', () => {
  test('the retired head and both sub-statements carry their recorded SHA-256', () => {
    expect(sha256(HEAD)).toBe('45f20dc72edb4a1dcd9cdd78f3a6d6b982aa3db3937e84033636ac18d286dc22');
    expect(PTA_STATEMENT.includes(HEAD)).toBe(true);
    expect(REC_FRAGMENT.startsWith(HEAD)).toBe(true);
    for (const o of ORACLES) {
      expect(Buffer.byteLength(o.sql), o.name).toBe(o.bytes);
      expect(placeholders(o.sql), o.name).toBe(o.binds);
      expect(sha256(o.sql), o.name).toBe(o.sha);
      expect(o.sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the native registries carry the retired head bytes verbatim for both array expressions', () => {
    const helper = readAbsent('adapters/read-tail-family-r42.ts');
    expect((helper.match(/export const jsonbArrayHeadSql =/g) ?? []).length).toBe(0);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(port).toContain(RENDER_DECISIONS);
    expect(port).toContain(REC_FRAGMENT);
    expect(port).toContain('pub const PC_EMPLOYEE_REQUEST_LIST: &str');
    expect(userMgmt).toContain(RENDER_RULE);
    expect(sha256(RENDER_RULE)).toBe(sha256(HEAD + RULE_EXPR + ')'));
    expect(sha256(RENDER_DECISIONS)).toBe(sha256(HEAD + DECISIONS_EXPR + ')'));
  });

  test('byte oracles survive lane 12 retirement of the people-template statement', () => {
    // Both statements are now executed by their native owners; TS carries
    // neither, but their historical bytes stay pinned here and in Rust.
    expect(sha256(PTA_STATEMENT)).toBe(ORACLES[1].sha);
    expect(userMgmt).toContain("SELECT 1 FROM um_groups WHERE company_id=$1 AND NOT (definition->>'archived')::boolean");
    expect(userMgmt).toContain(`EXISTS(${RENDER_RULE} x`);
    expect(port).toContain(REC_FRAGMENT);
    expect(sha256(REC_FRAGMENT)).toBe(ORACLES[2].sha);
  });
});

describe('Identity access read-tail r42 wiring', () => {
  test('the TS head helper is retired; both sites route through native owners with binds untouched', () => {
    const pta = readAbsent('adapters/people-template-attributes.ts');
    const rec = readAbsent('adapters/records-employee-requests-facts.ts');
    // Lane 12 retired the people-template site; its read is a native transport.
    expect(pta).not.toContain("from './read-tail-family-r42'");
    expect(pta).toContain("from './native-lane-12/client'");
    expect(rec).not.toContain("from './read-tail-family-r42'");
    expect(rec).not.toContain('jsonbArrayHeadSql');
    expect(calls('adapters/people-template-attributes.ts')).toBe(0);
    expect(calls('adapters/records-employee-requests-facts.ts')).toBe(0);
    expect(pta.includes(HEAD)).toBe(false);
    expect(rec.includes(HEAD)).toBe(false);
    expect(rec).toContain('pc_employee_request_list');
    expect(rec).toContain('planIdentityStatement');
    expect(rec).toContain('companyId, branchId, branchId2, departmentId, departmentId2, value, userId, userId2, userId3, userId4, userId5, userId6');
  });

  test('authority evaluation, terminal locks, native routes and public contracts stay untouched', () => {
    const pins: [string, string][] = [
      ['adapters/people-template-attributes.ts', '1ef200b1b038dec3d071ab0e968d9ed819ef6d71d1a863be2a225ac0bef6ec05'],
      ['adapters/records-employee-requests-facts.ts', 'a23c90c47a6a632f9450074fc213c2f4ee5c2827247028d0fad0448c09c2add5'],
      ['adapters/attachment-read-sources.ts', '7ede5725e274e8e8a492b8e741f1bb873dd70306fb88327f4bf75b45609720e3'],
      ['adapters/native-session.ts', '92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
      ['public/iam-inspector.ts', '9def3f569df74a77249387054346c6da725f0336fbc2ccaea6ca3811f029745d'],
      ['public/people-lifecycle-facts.ts', 'ae51117d08b43e0a381cf9338261b2d6ba8a22d9d32b3804b12f7dbde15711eb'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
    // Lane 142 retired the r38-r42 TS helpers (see r40/r41 parity tests).
    for (const rel of ['adapters/read-tail-family-r38.ts', 'adapters/read-tail-family-r39.ts', 'adapters/read-tail-family-r40.ts', 'adapters/read-tail-family-r41.ts', 'adapters/read-tail-family-r42.ts'])
      expect((readAbsent(rel).match(/SELECT /g) ?? []).length, rel).toBe(0);
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_ATTACHMENT_READ_LOCKS: &str = "LOCK TABLE iam_reviews,iam_migrations,iam_connections,iam_connection_previews,iam_mappings,iam_audit IN SHARE ROW EXCLUSIVE MODE"');
    expect(readAbsent('adapters/attachment-read-sources.ts')).toContain("planIdentityStatement(database, 'pc_attachment_read_locks', [])");
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access read-tail r42 retirement check', () => {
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
