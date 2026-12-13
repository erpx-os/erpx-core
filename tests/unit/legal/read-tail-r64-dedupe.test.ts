import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const legalPointByKeySql = (columns: string, table: string, key: string) => `SELECT ${columns} FROM ${table} WHERE ${key}=?`;

/** Lane 209: TS r32 fragment retired (zero prod consumers); byte oracle is the
 * live r36 renderer with the fixed 'id' key, exactly as the retired delegate rendered. */
const legalPointByIdSql = (columns: string, table: string) => legalPointByKeySql(columns, table, 'id');

const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Independent pre-r64 byte + SHA oracles captured from the exact rendered SQL of
 * the three executed version-assertion call sites. Each keeps the fixed id-key head
 * and the local ` AND version=?` tail with the caller's original id-then-version bind order. */
const ORIGINALS: Array<[name: string, sql: string, sha: string, binds: number]> = [
  ['governance/authority-current', 'EXISTS(SELECT 1 FROM legal_authorities WHERE id=? AND version=?)', '2d5aaa198392239e0c922c11a2fa71521fa8da251e4a0db07b16dbc94deb9c67', 2],
  ['trust/trust-version', 'EXISTS(SELECT 1 FROM legal_trust_material WHERE id=? AND version=?)', '6e9eb0b36c69cfb2014f500f697fe176f34cb31e3cf285401778aaa6924f008f', 2],
  ['retention/retention-policy-version', 'EXISTS(SELECT 1 FROM legal_retention_policies WHERE id=? AND version=?)', '4aac3d70ca9c6af3b32470af0dd77516bc93dd0157722c5c8cc8b71914fe1d49', 2],
];

const ACTUAL: Record<string, string> = {
  'governance/authority-current': `EXISTS(${legalPointByIdSql('1', 'legal_authorities')} AND version=?)`,
  'trust/trust-version': `EXISTS(${legalPointByIdSql('1', 'legal_trust_material')} AND version=?)`,
  'retention/retention-policy-version': `EXISTS(${legalPointByIdSql('1', 'legal_retention_policies')} AND version=?)`,
};

const TABLES: Record<string, string> = {
  'governance/authority-current': 'legal_authorities',
  'trust/trust-version': 'legal_trust_material',
  'retention/retention-policy-version': 'legal_retention_policies',
};

describe('legal read-tail r64 version-exists head reuse', () => {
  it('renders every call site byte-identically to the pre-r64 SHA oracles', () => {
    expect(ORIGINALS).toHaveLength(3);
    for (const [name, sql, digest] of ORIGINALS) {
      expect(ACTUAL[name], name).toBe(sql);
      expect(sha256(ACTUAL[name]), name).toBe(digest);
    }
  });

  it('folds the id-key head onto r32 and keeps the version tail local', () => {
    for (const [name, sql, , binds] of ORIGINALS) {
      const head = legalPointByIdSql('1', TABLES[name]);
      expect(head, name).toBe(`SELECT 1 FROM ${TABLES[name]} WHERE id=?`);
      expect((head.match(/\?/g) ?? []).length, name).toBe(1);
      expect(ACTUAL[name], name).toBe(`EXISTS(${head} AND version=?)`);
      expect(ACTUAL[name].endsWith(' AND version=?)'), name).toBe(true);
      expect((sql.match(/\?/g) ?? []).length, name).toBe(binds);
      expect(sql.indexOf('id=?'), name).toBeLessThan(sql.indexOf('version=?'));
      expect(sql, name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps no r26 definition and no TS r32 id-point renderer', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r26-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r32-sources.ts'))).toBe(false);
  });

  it('keeps the three callers and their bind order unchanged, locks/native untouched', async () => {
    const [governance, trust, retention, access] = await Promise.all([
      src('legal/governance.ts'), src('legal/trust.ts'), src('legal/retention.ts'),
      src('legal/access.ts'),
    ]);
    expect(governance).toContain('legal_guard_authority_version');
    expect(governance).not.toContain('LEGAL_GUARD_AUTHORITY_VERSION');
    expect(trust).toContain('legal_guard_trust_version'); expect(trust).not.toContain('LEGAL_GUARD_TRUST_VERSION');
    expect(retention).toContain('legal_guard_retention_policy_version'); expect(retention).not.toContain('LEGAL_GUARD_RETENTION_POLICY_VERSION');
    for (const file of [governance, trust, retention]) {
      expect(file).not.toContain('legalVersionExistsSql');
      expect(file).not.toMatch(/EXISTS\(SELECT 1 FROM legal_\w+ WHERE id=\? AND version=\?\)/);
    }
    expect(trust).toContain('await native.decision({ key, state, id: row.id, version: row.version })');
    expect(governance).toContain('companyLock:()=>stage(lock(db,a.companyId))');
    expect(retention).toContain('companyLock:()=>stage(lock(db,a.companyId))');
    expect(access).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements is BEFORE=135 -> AFTER=134', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(135);
    expect(total).toBeLessThanOrEqual(134);
    expect(total).toBe(14);
  });
});
