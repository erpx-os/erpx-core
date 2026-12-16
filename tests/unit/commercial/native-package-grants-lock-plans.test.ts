import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { nativeCommercialOwnerRead } from '../../../modules/commercial/server/src/adapters/native-owner-read';

const srcRoot = resolve(__dirname, '../../../modules/commercial/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Byte oracles captured from the retired TypeScript literals. Both statements
// stay caller-owned: the native route plans their exact bytes, the caller binds
// and executes them on its own transaction.
const PACKAGE_KEY = 'SELECT pg_advisory_xact_lock(hashtextextended(?,0))';
const REVISION_ANCHOR = 'SELECT version FROM company_package_revisions WHERE company_id=? FOR UPDATE';

describe('native Commercial package-grant lock plans', () => {
  const envKeys = [
    'ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG',
    'ERPX_NATIVE_COMMERCIAL_CONFIG',
    'ERPX_NATIVE_BILLING_CONFIG',
    'ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG',
  ] as const;
  const originals = new Map(envKeys.map((key) => [key, process.env[key]]));
  const envKey = envKeys[0];
  beforeEach(() => {
    process.env[envKey] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994',
      host: 'acme.example.test',
      holdingSlug: 'acme',
      origin: 'https://acme.example.test',
      timeoutMs: 1000,
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('requests the owner-planned fence and revision anchor with no caller SQL', async () => {
    const kinds: string[] = [];
    const sql = { 'package-grants.package-key': PACKAGE_KEY, 'package-grants.revision-anchor': REVISION_ANCHOR };
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const kind = (JSON.parse(String(init.body)) as { kind: string }).kind;
      kinds.push(kind);
      return new Response(JSON.stringify({ data: { sql: sql[kind as keyof typeof sql] } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    }));
    expect(await nativeCommercialOwnerRead('package-grants.package-key')).toBe(PACKAGE_KEY);
    expect(await nativeCommercialOwnerRead('package-grants.revision-anchor')).toBe(REVISION_ANCHOR);
    expect(kinds).toEqual(['package-grants.package-key', 'package-grants.revision-anchor']);
  });

  it('pins the exact statement bytes with SHA-256 and length oracles', () => {
    expect(PACKAGE_KEY).toHaveLength(51);
    expect(sha(PACKAGE_KEY)).toBe('23b44fbfefac19227fcd7c247694cec69edcf9221a358f2f9de17492654ef779');
    expect(REVISION_ANCHOR).toHaveLength(75);
    expect(sha(REVISION_ANCHOR)).toBe('24151320c34a7cb108c99e2d36595b33795f939f1262e000a32fc60060e81b73');
  });

  it('the native domain registry owns both exact literals and their kinds', () => {
    const domain = src('domain/owner_read.rs');
    expect(domain).toContain('pub const PACKAGE_KEY: &str = "package-grants.package-key";');
    expect(domain).toContain('pub const REVISION_ANCHOR: &str = "package-grants.revision-anchor";');
    expect(domain).toContain(`pub const SQL_PACKAGE_KEY: &str = "${PACKAGE_KEY}";`);
    expect(domain).toContain(`    "${REVISION_ANCHOR}";`);
    expect(domain).toContain('PACKAGE_KEY => Some(SQL_PACKAGE_KEY)');
    expect(domain).toContain('REVISION_ANCHOR => Some(SQL_REVISION_ANCHOR)');
    expect(src('public/owner_read.rs')).toContain('SQL_PACKAGE_KEY');
    expect(src('public/owner_read.rs')).toContain('SQL_REVISION_ANCHOR');
  });

  it('moves both package-grant literals out of the TS adapter', () => {
    const adapter = src('adapters/package-grants.ts');
    expect(adapter).toContain("nativeCommercialOwnerRead('package-grants.package-key')");
    expect(adapter).toContain("nativeCommercialOwnerRead('package-grants.revision-anchor')");
    expect(adapter).not.toContain('SELECT pg_advisory_xact_lock');
    expect(adapter).not.toContain('SELECT version FROM company_package_revisions');
    expect(adapter).toContain("executeNativeRun(database, { sql: await nativeCommercialOwnerRead('package-grants.package-key'), values: [`commercial.package:${key}`] })");
    expect(adapter).toContain("executeNativeFirst(database, { sql: await nativeCommercialOwnerRead('package-grants.revision-anchor'), values: [companyId] })");
  });

  it('moves the purchase-command boundary locks into the native contract', () => {
    const boundary = src('public/purchase-boundary-client.ts');
    expect(boundary).not.toContain('SELECT pg_advisory_xact_lock');
    expect(boundary).not.toContain('SELECT package_id FROM company_package_grants');
    expect(boundary).not.toContain('SELECT company_id,package_id FROM company_package_grants');
    expect(boundary).toContain('nativeCommercialLockStatement(database, COMMERCIAL_LOCK_COMPANY_FENCE');
    expect(boundary).toContain('nativeCommercialLockStatement(database, COMMERCIAL_LOCK_HOLDING_SWEEP');
    expect(boundary).toContain('nativeCommercialLockStatement(database, COMMERCIAL_LOCK_COMPANY_GRANT_IDS');
    expect(boundary).toContain('nativeCommercialLockStatement(database, COMMERCIAL_LOCK_HOLDING_GRANT_PAIRS');
    expect(boundary).not.toContain('plans.locks.');
    const plans = JSON.parse(src('adapters/commercial-native-plans.json')) as { locks: Record<string, string> };
    expect(plans.locks.companyFence).toBe(PACKAGE_KEY);
    expect(plans.locks.companyGrantIds).toBe('SELECT package_id FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE');
    expect(plans.locks.holdingGrantPairs).toBe('SELECT company_id,package_id FROM company_package_grants ORDER BY company_id,package_id FOR SHARE');
    const domain = src('domain/owner_read.rs');
    expect(domain).toContain('pub const COMPANY_FENCE: &str = "purchase-boundary.company-fence";');
    expect(domain).toContain('pub const HOLDING_SWEEP: &str = "purchase-boundary.holding-sweep";');
  });

  it('retirement:ts-statements pins 11 -> 2', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
  });
});
