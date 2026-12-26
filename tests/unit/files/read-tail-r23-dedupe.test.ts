import { afterAll, describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { resolve } from 'node:path';
import { historicalSource, sqlLiterals } from './historical-source';
import { hospitalityOwnerProjectionSources } from '@erpx/commerce-server/public/hospitality-owner-projection-sources';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const BASE = '6af9d4c9453f36c6fd9bf9ef4f94ba39890f180f';
const before = (name: string) => historicalSource(BASE, `modules/files/server/src/adapters/${name}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const rust = () => readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');

const commerceRust = readFileSync(resolve(srcRoot, '../../../commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8');
const dedupeSql: Record<string, string> = {};
for (const match of commerceRust.matchAll(/const SQL_DEDUPE_([A-Z_]+): &str = r#"([\s\S]*?)"#;/g)) {
  if (match[1] !== undefined && match[2] !== undefined) dedupeSql[match[1]] = match[2];
}
const server: Server = createServer((req, res) => {
  const chunks: Buffer[] = [];
  req.on('data', chunk => chunks.push(Buffer.from(chunk)));
  req.on('end', () => {
    const body: { kind?: unknown } = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}');
    const sql = typeof body.kind === 'string' ? dedupeSql[body.kind.replace('commerce_rd_dedupe_', '').toUpperCase()] : undefined;
    if (sql === undefined) {
      res.writeHead(400, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { code: 'UNKNOWN_KIND', message: 'unknown kind' } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ data: { statements: [{ sql, values: [] }] } }));
  });
});
await new Promise<void>(resolveListen => server.listen(0, '127.0.0.1', resolveListen));
const address = server.address();
if (!address || typeof address === 'string') throw new Error('no listener');
const originalConfig = process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${address.port}`,
  host: 'acme.example.com',
  holdingSlug: 'acme',
  origin: 'https://acme.example.com',
  timeoutMs: 1000,
});
afterAll(async () => {
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  else process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = originalConfig;
  await new Promise<void>(resolveClose => server.close(() => resolveClose()));
});
const PROJ = (await hospitalityOwnerProjectionSources()).commerce_fulfillment_evidence;
const GUARD = `a.owner_type='commerce_order_delivery' AND a.owner_id=? AND a.purpose='proof_of_delivery' AND a.revoked_at IS NULL AND NOT EXISTS(SELECT 1 FROM attachment_links canonical WHERE canonical.attachment_id=a.id) AND NOT EXISTS(SELECT 1 FROM (${PROJ}) e WHERE e.attachment_id=a.id)`;

const COMMERCE_DELIVERY_GUARD_SQL = GUARD;

const readOnly = (sql: string) => {
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|\bcount\s*\(/i);
};

const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

describe('Files read-tail r23 parameterized-family dedupe', () => {
  test('canonical helper is the exact byte-identical commerce delivery guard', () => {
    expect(COMMERCE_DELIVERY_GUARD_SQL).toBe(GUARD);
    readOnly(COMMERCE_DELIVERY_GUARD_SQL);
    expect(commerceRust).toContain('pub const RD_DEDUPE_FULFILLMENT_EVIDENCE: &str = "commerce_rd_dedupe_fulfillment_evidence";');
    expect(readFileSync(resolve(srcRoot, '../../../commerce/server/src/adapters/hospitality-owner-projection-sources.ts'), 'utf8'))
      .toContain('planCached("commerce_rd_dedupe_fulfillment_evidence")');
    expect(PROJ).toBe(dedupeSql.FULFILLMENT_EVIDENCE);
    expect(rust()).toContain(`a.id=? AND ${GUARD.replaceAll('"', '\\"')}`);
    expect(`FROM attachments a WHERE ${COMMERCE_DELIVERY_GUARD_SQL} ORDER BY a.created_at DESC,a.id`)
      .toBe(`FROM attachments a WHERE ${GUARD} ORDER BY a.created_at DESC,a.id`);
    expect(`FROM attachments a WHERE a.id=? AND ${COMMERCE_DELIVERY_GUARD_SQL}`)
      .toBe(`FROM attachments a WHERE a.id=? AND ${GUARD}`);
    expect(`EXISTS(SELECT 1 FROM attachments a WHERE a.id=? AND ${COMMERCE_DELIVERY_GUARD_SQL})`)
      .toBe(`EXISTS(SELECT 1 FROM attachments a WHERE a.id=? AND ${GUARD})`);
  });

  test('helper is defined exactly once in the canonical owner', () => {
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts'))).toBe(false);
  });

  test('the three retired Commerce reads are native owner-port kinds', () => {
    const cf = src('commerce-facts.ts');
    const base = before('commerce-facts.ts');
    expect(sqlLiterals(cf)).toEqual([]);
    expect(sqlLiterals(base)).toHaveLength(5);
    expect(count(base, '${COMMERCE_DELIVERY_GUARD_SQL}')).toBe(3);
    expect(count(cf, '${COMMERCE_DELIVERY_GUARD_SQL}')).toBe(0);
    expect(cf).not.toContain(GUARD.slice(0, 60));

    for (const [method, kind] of [
      ['readAttachments1', 'RD_FILES_COMMERCE_DELIVERY_ROWS'],
      ['readAttachments2', 'RD_FILES_COMMERCE_DELIVERY_EXISTS'],
      ['guardRule23', 'files_guard_commerce_delivery'],
    ] as const) {
      expect(count(base, `${method}:`)).toBe(1);
      expect(count(cf, `${method}:`)).toBe(1);
      expect(count(cf, `'${kind}'`)).toBe(1);
    }
    for (const kind of [
      'RD_FILES_COMMERCE_DELIVERY_ROWS',
      'RD_FILES_COMMERCE_DELIVERY_EXISTS',
    ]) expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);
    expect(count(rust(), 'pub const FILES_GUARD_COMMERCE_DELIVERY: &str = "files_guard_commerce_delivery";')).toBe(1);
  });

  test('advisory, set-lock, count and revision reads use exact native kinds', () => {
    const sr = src('attachments/service-repository.ts');
    const base = before('attachments/service-repository.ts');
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'SELECT count(DISTINCT candidate.id)',
      'SELECT COALESCE(max(revision),0)+1 AS next_revision',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(base, needle)).toBe(1);
    }
    expect(sqlLiterals(sr)).toHaveLength(0);
    expect(sqlLiterals(base)).toHaveLength(62);

    expect(count(sr, "'RD_FILES_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_LEGAL_ADVISORY'")).toBe(1);
    expect(count(sr, "'RD_FILES_SET_LOCK'")).toBe(2);
    expect(count(sr, "'RD_FILES_SET_BY_ID_FOR_UPDATE'")).toBe(1);
    expect(count(sr, "'RD_FILES_DRAFT_SET_COUNT'")).toBe(1);
    expect(count(sr, "'RD_FILES_PUBLICATION_NEXT_REVISION'")).toBe(1);
    for (const kind of [
      'RD_FILES_ADVISORY',
      'RD_FILES_LEGAL_ADVISORY',
      'RD_FILES_SET_LOCK',
      'RD_FILES_SET_BY_ID_FOR_UPDATE',
      'RD_FILES_DRAFT_SET_COUNT',
      'RD_FILES_PUBLICATION_NEXT_REVISION',
    ]) expect(count(rust(), `pub const ${kind}: &str = "${kind}";`)).toBe(1);

    expect(rust()).toContain('const SQL_RD_FILES_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";');
    expect(rust()).toContain('const SQL_RD_FILES_LEGAL_ADVISORY: &str =\n    "SELECT pg_advisory_xact_lock(hashtextextended(\'legal-files\',0))";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_LOCK: &str =\n    "SELECT state FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(rust()).toContain('const SQL_RD_FILES_SET_BY_ID_FOR_UPDATE: &str =\n    "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";');
    expect(count(rust(), 'SELECT count(DISTINCT candidate.id)')).toBe(1);

    expect(existsSync(resolve(adapterDir, 'read-tail-dedupe-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r23 BEFORE=304 baseline', () => {
    let total = 0;
    let literal = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          total += selectCount(text);
          literal += literalSelectCount(text);
        }
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(304);
    expect(literal).toBeLessThan(304);
  });
});
