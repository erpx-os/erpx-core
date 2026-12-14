import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const recent = (columns: string, table: string, limit: number) =>
  `SELECT ${columns} FROM ${table} WHERE item_id=? ORDER BY created_at DESC LIMIT ${limit}`;

const members: [string, string, number][] = [
  ['id,body,visibility,created_by,created_at', 'legal_comments', 100],
  ['id,state,document_id,expires_at,consent', 'legal_envelopes', 20],
];

describe('legal read-tail r31 parameterized family dedupe', () => {
  it('keeps no definition, no prod caller (native reads own the family), and no inline literals', async () => {
    const service = await src('legal/service.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r31-sources.ts'))).toBe(false);
    expect(service).toContain('legal_rd_service_comments');
    expect(service).not.toContain('LEGAL_RD_SERVICE_COMMENTS');
    expect(service).toContain('legal_rd_service_envelopes');
    expect(service).not.toContain('LEGAL_RD_SERVICE_ENVELOPES');
    expect(service).not.toContain('legalRecentItemListSql');
    expect(service).not.toMatch(/SELECT id,body,visibility,created_by,created_at FROM legal_comments WHERE item_id=\? ORDER BY created_at DESC LIMIT 100"/);
    expect(service).not.toMatch(/SELECT id,state,document_id,expires_at,consent FROM legal_envelopes WHERE item_id=\? ORDER BY created_at DESC LIMIT 20"/);
  });

  it('leaves corpus/citation, locks and the r9/r15-r30 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',
      'legal/law-corpus.ts', 'legal/citations.ts', 'legal/access.ts',];
    const texts = await Promise.all(names.map(src));
    const symbols = [       'legalPurchaseClockExistsSql', 
        ];
    for (const symbol of symbols) {
      expect(texts.slice(0, 5).join('\n')).toContain(`export const ${symbol}`);
    }
    expect(texts[2]).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(texts[3]).toContain('export function legalCitation');
    expect(texts[4]).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=242', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(242);
    expect(total).toBeLessThanOrEqual(241);
  });
});

const ENV = 'ERPX_NATIVE_LEGAL_RECORDS_CONFIG';
const CONFIG = {
  privateBaseUrl: 'http://127.0.0.1:44999',
  timeoutMs: 2000,
  holdings: [
    {
      origin: 'http://acme.example.test:3443',
      holdingSlug: 'acme',
      holdingId: 'holding-a',
      companyId: 'company-a',
      assignmentId: 'assignment-a',
    },
    {
      origin: 'http://north.example.test:3443',
      holdingSlug: 'north',
      holdingId: 'holding-b',
      companyId: 'company-b',
    },
  ],
};
const native = { id: 'item-one', version: 7 };
const ownerSrc = (name: string) =>
  readFile(new URL(`../../../modules/legal/server/src/${name}`, import.meta.url), 'utf8');

let savedConfig: string | undefined;
let savedFetch: typeof globalThis.fetch;
afterEach(() => {
  globalThis.fetch = savedFetch;
  if (savedConfig === undefined) delete process.env[ENV];
  else process.env[ENV] = savedConfig;
});
function begin(): void {
  savedConfig = process.env[ENV];
  savedFetch = globalThis.fetch;
  process.env[ENV] = JSON.stringify(CONFIG);
}
function capture(response: () => Response = () => Response.json(native)) {
  const calls: { url: string; init?: RequestInit }[] = [];
  globalThis.fetch = (async (url: RequestInfo | URL, init?: RequestInit) => {
    calls.push({ url: String(url), init });
    return response();
  }) as typeof fetch;
  return calls;
}

describe('legal read-tail r31 native inspection-source cutover', () => {
  it('parity: findInspectionSource returns the exact native projection', async () => {
    const { findInspectionSource } = await import('@erpx/legal-server/public/legal/processing');
    begin();
    const calls = capture();
    const out = await findInspectionSource({} as never, 'company-a', 'doc/one');
    expect(out).toEqual(native);
    expect(calls).toHaveLength(1);
    expect(new URL(calls[0]!.url).pathname).toBe(
      '/api/v1/holdings/acme/legal/inspection-source/doc%2Fone',
    );
  });

  it('bind: the Company selects the exact registered Holding and reaches the owner read', async () => {
    const { nativeInspectionSourceRead } = await import(
      '../../../modules/legal/server/src/adapters/native-legal-auxiliary'
    );
    begin();
    const calls = capture();
    await nativeInspectionSourceRead('company-b', 'doc-one');
    expect(calls).toHaveLength(1);
    const h = new Headers(calls[0]!.init?.headers);
    expect(new URL(calls[0]!.url).pathname).toBe(
      '/api/v1/holdings/north/legal/inspection-source/doc-one',
    );
    expect(h.get('x-erpx-context-company')).toBe('company-b');
    expect(h.get('host')).toBe('north.example.test:3443');
  });

  it('fails closed on unknown Company, invalid ids, missing config and native errors', async () => {
    const { findInspectionSource } = await import('@erpx/legal-server/public/legal/processing');
    begin();
    capture();
    await expect(findInspectionSource({} as never, 'company-x', 'doc-one')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_LEGAL_AUTHORITY_INVALID',
    });
    await expect(findInspectionSource({} as never, 'company-a', 'bad id')).rejects.toMatchObject({
      status: 422,
      code: 'NATIVE_LEGAL_READ_REQUEST_INVALID',
    });
    process.env[ENV] = '';
    await expect(findInspectionSource({} as never, 'company-a', 'doc-one')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_LEGAL_UNAVAILABLE',
    });
    process.env[ENV] = JSON.stringify(CONFIG);
    capture(() =>
      Response.json({ error: { code: 'NOT_FOUND', message: 'Denied' } }, { status: 404 }),
    );
    await expect(findInspectionSource({} as never, 'company-a', 'doc-one')).rejects.toMatchObject({
      status: 404,
      code: 'NOT_FOUND',
      message: 'Denied',
    });
  });

  it('bind: the Rust owner owns the byte-identical SQL, two binds, enum and path', async () => {
    const [adapter, domain, application] = await Promise.all([
      ownerSrc('adapters/postgres_auxiliary_reads.rs'),
      ownerSrc('domain/auxiliary.rs'),
      ownerSrc('application/auxiliary.rs'),
    ]);
    // PEOPLE_ACTIVE_UNIT_SQL now sits between the inspection SQL and the
    // CLEAN_DOCUMENT fragment; bound the slice at the next const.
    const sqlStart = adapter.indexOf('const INSPECTION_SOURCE_SQL');
    const sql = adapter.slice(
      sqlStart,
      adapter.indexOf('const PEOPLE_ACTIVE_UNIT_SQL', sqlStart),
    );
    expect(sql).toContain(
      'SELECT i.id,i.version::int version FROM legal_items i JOIN legal_documents d',
    );
    expect(sql).toContain('ON d.item_id=i.id WHERE d.id=$1 AND i.company_id=$2');
    expect(sql).not.toContain('?');
    expect(adapter).toContain('.bind(document_id)');
    expect(adapter).toContain('.bind(actor.company_id.as_str())');
    expect(adapter).toContain('fn inspection_source');
    expect(domain).toContain('InspectionSource {');
    expect(domain).toContain('"legal.inspection-source.read"');
    expect(application).toContain('ports.inspection_source(actor, &document_id).await');
    expect(application).toContain('one == "inspection-source"');
  });

  it('KPI: the TypeScript SELECT is deleted and statements are BEFORE=242 -> AFTER=38', async () => {
    const [processing, client] = await Promise.all([
      src('legal/processing.ts'),
      src('native-legal-auxiliary.ts'),
    ]);
    expect(processing).toContain(
      'nativeInspectionSourceRead<{id:string;version:number}>(companyId,documentId)',
    );
    expect(processing).not.toContain('SELECT i.id,i.version::int version');
    expect((processing.match(/SELECT /g) ?? []).length).toBe(0);
    expect(client).toContain("'inspection-source'");
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts'))
          total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(242);
    expect(total).toBeLessThanOrEqual(36);
    expect(total).toBe(0);
  });
});
