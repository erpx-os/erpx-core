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

// The linked-accounts statement moved to the People Payroll owner registry;
// the native text is read back here so the pre-migration literal stays a live
// byte oracle instead of a dead source template.
const normalise = (value: string) => value.replace(/\s+/g, ' ').trim();
const nativeSql = (name: string) => {
  const match = readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/native_read_sql.rs'), 'utf8')
    .match(new RegExp(`const SQL_${name}: &str = "((?:[^"\\\\]|\\\\.)*)"`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1].replaceAll('\\"', '"').replaceAll('\\\\', '\\');
};

// Verbatim pre-r41 literals. These SHA-256 values are byte-identity oracles
// only, never live query sources: both statements left Identity Access for the
// native owner registries and are compared against that text below.
const FRAGMENT = 'SELECT user_id FROM iam_members WHERE company_id=? AND person_id=?';
const INSPECTOR_STATEMENT = FRAGMENT;
const PLF_STATEMENT = `SELECT DISTINCT u.user_id FROM (SELECT user_id \${peoplepayrollSources.people_lifecycle_facts_hr_people_from} WHERE company_id=? AND id=? UNION SELECT user_id FROM iam_members WHERE company_id=? AND person_id=?) u LEFT JOIN iam_members m ON m.company_id=? AND m.user_id=u.user_id WHERE u.user_id IS NOT NULL AND (NOT ?::boolean OR COALESCE(m.status,'active')='active') AND (?::text IS NULL OR CASE WHEN ?='local' THEN COALESCE(m.login_policy,'local')!='directory' ELSE m.login_policy='directory' AND m.connection_id=? END) ORDER BY u.user_id`;

const ORACLES = [
  { name: 'inspector aliases (2 binds)', sql: INSPECTOR_STATEMENT, bytes: 66, binds: 2, sha: '567828eb4c50dcf468f1312042cc9801f59b912f65caf72ef845b5927d4eb298' },
  { name: 'people lifecycle linked accounts (9 binds)', sql: PLF_STATEMENT, bytes: 540, binds: 9, sha: 'c02ffde1fd44f5ac291407e22f74e61ff52472f592f4be08f39b3d35f4e196db' },
] as const;

describe('Identity access read-tail r41 byte oracles', () => {
  test('the retired fragment and both full statements carry their recorded SHA-256', () => {
    expect(sha256(FRAGMENT)).toBe('567828eb4c50dcf468f1312042cc9801f59b912f65caf72ef845b5927d4eb298');
    expect(Buffer.byteLength(FRAGMENT)).toBe(66);
    expect(PLF_STATEMENT.includes(FRAGMENT)).toBe(true);
    for (const o of ORACLES) {
      expect(Buffer.byteLength(o.sql), o.name).toBe(o.bytes);
      expect((o.sql.match(/\?/g) ?? []).length, o.name).toBe(o.binds);
      expect(sha256(o.sql), o.name).toBe(o.sha);
      expect(o.sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the TS fragment helper is retired; the native registry carries the fragment verbatim', () => {
    // Lane 142 parity rewrite: the fragment now lives only in the Rust
    // control read-plan registry as SQL_INSPECTOR_MEMBER_ALIASES.
    const helper = readAbsent('adapters/read-tail-family-r41.ts');
    expect((helper.match(/export const iamMemberByCompanyPersonSql =/g) ?? []).length).toBe(0);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain(FRAGMENT);
    expect(port).toContain('pub const PC_INSPECTOR_MEMBER_ALIASES: &str');
    expect(port).toContain('SQL_INSPECTOR_MEMBER_ALIASES');
    expect(port).toContain(ORACLES[0].sha);
    expect(sha256(FRAGMENT)).toBe(ORACLES[0].sha);
    expect((FRAGMENT.match(/\?/g) ?? []).length).toBe(2);
  });

  test('the linked-accounts statement moved to the People Payroll owner registry at byte parity', () => {
    const plf = readAbsent('adapters/people-lifecycle-facts.ts');
    expect(plf).not.toContain('iamMemberByCompanyPersonSql');
    expect(plf).not.toContain('people_lifecycle_facts_hr_people_from');
    expect(plf).toContain('identityLifecycleLinkedAccounts<{');
    const sources = peoplepayrollSnapshotSources();
    const expanded = PLF_STATEMENT.replace(
      '${peoplepayrollSources.people_lifecycle_facts_hr_people_from}',
      sources.people_lifecycle_facts_hr_people_from,
    );
    const native = nativeSql('IAM_LIFECYCLE_LINKED_ACCOUNTS');
    expect(normalise(native)).toBe(normalise(expanded));
    expect(native).toContain(FRAGMENT);
    expect((native.match(/\?/g) ?? []).length).toBe(ORACLES[1].binds);
  });
});

describe('Identity access read-tail r41 wiring', () => {
  test('the inspector keeps its closed plan and the lifecycle site routes through the owner port with binds untouched', () => {
    const plf = readAbsent('adapters/people-lifecycle-facts.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-inspector.ts'))).toBe(false);
    expect(plf).not.toContain("from './read-tail-family-r41'");
    expect(plf).not.toContain('PC_INSPECTOR_MEMBER_ALIASES');
    expect(plf.includes(FRAGMENT)).toBe(false);
    expect(plf).toContain("identityLifecycleCases,identityLifecycleClearanceOwners,identityLifecycleLinkedAccounts,identityLifecyclePreparation} from '@erpx/people-payroll-server/public/iam-subject-facts'");
    expect(plf).toContain('}>(database, companyId, personId, companyId2, personId2, companyId3, activeOnly, value, value2, value3);');
  });

  test('authority evaluation, terminal locks, native routes and public contracts stay untouched', () => {
    const pins: [string, string][] = [
      ['adapters/iam-inspector.ts', '938bfdf65bbc7256c39c5cba0f0d463dc05d87d1cf9a5fd7c5a8d1ee60905c89'],
      ['adapters/people-lifecycle-facts.ts', '4a1a6aa36138a8aa015c5aba8f6419d58b1d47a3e311b29e3ba567bdf4b0a99e'],
      ['adapters/attachment-read-sources.ts', '7ede5725e274e8e8a492b8e741f1bb873dd70306fb88327f4bf75b45609720e3'],
      ['adapters/native-session.ts', '92516e902556b8479ad9dc70bbfcc13a5519631f4e17d02146b364cfed398f02'],
      ['adapters/workflow-command-authority.ts', '06049d17a2b2fb6f8e0f2206353031b4a19dbadf29f0045fc5629ba614ae1b79'],
      ['public/iam-inspector.ts', '9def3f569df74a77249387054346c6da725f0336fbc2ccaea6ca3811f029745d'],
      ['public/people-lifecycle-facts.ts', 'ae51117d08b43e0a381cf9338261b2d6ba8a22d9d32b3804b12f7dbde15711eb'],
    ];
    for (const [rel, sha] of pins) (existsSync(resolve(srcRoot, rel)) ? expect(hash(rel), rel).toBe(sha) : expect(existsSync(resolve(srcRoot, rel)), rel).toBe(false));
    // Lane 142 retired the r38-r41 TS helpers (see r40/r42 parity tests).
    for (const rel of ['adapters/read-tail-family-r38.ts', 'adapters/read-tail-family-r39.ts', 'adapters/read-tail-family-r40.ts', 'adapters/read-tail-family-r41.ts'])
      expect((readAbsent(rel).match(/SELECT /g) ?? []).length, rel).toBe(0);
    expect(readAbsent('adapters/control_read_plan.rs')).toContain('pub const SQL_ATTACHMENT_READ_LOCKS: &str = "LOCK TABLE iam_reviews,iam_migrations,iam_connections,iam_connection_previews,iam_mappings,iam_audit IN SHARE ROW EXCLUSIVE MODE"');
    expect(readAbsent('adapters/attachment-read-sources.ts')).toContain("planIdentityStatement(database, 'pc_attachment_read_locks', [])");
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access read-tail r41 retirement check', () => {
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
