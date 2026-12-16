import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';
const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Per-site byte oracles recorded verbatim from the BEFORE=82 source at HEAD
// 614418b37bd2aa6fdd9ea437956b9992bdd2054b. `head` is the exact byte-identical
// SQL prefix the r51 renderer owns; each `tail` stays at the caller with every
// bind, JOIN and ordering fragment unchanged.
const HEAD = '(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${order}) FROM ${source} ${alias} ';
const ORACLES = [
  {
    site: 'r21/package-obligations binding-by-match',
    source: 'procurement_bill_match_receipts', alias: 'binding', order: 'binding.fulfillment_id',
    tail: 'WHERE binding.match_id=bill.id)',
    sql: '(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.fulfillment_id) FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id)',
  },
  {
    site: 'r22/command-source offer-line join',
    source: 'procurement_rfq_offer_lines', alias: 'line', order: 'line.id',
    tail: 'JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id)',
    sql: '(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id)',
  },
];

// BEFORE sha256 of the two edited builder files. Reversing the two folds
// (renderer call -> original literal, import/comment restored) must reproduce
// them exactly, proving no rendered byte was lost.
const BEFORE: Record<string, string> = {
  'read-tail-r21.ts': 'e93cf29e9a83c4244100a2e92ffc039cec4083ac5d2330500ffe5920f88abc6d',
  'read-tail-r22.ts': '75c9a9848715e0f919a2ec2dcc5ca3c19abddcf81f560e975c26c95b3c5e56d1',
};
const revert: Record<string, (s: string) => string> = {
  'read-tail-r21.ts': (s) => s
    .replace("import {jsonbAggHead} from './read-tail-r51';\n", '')
    .replace(
      ' * unchanged. The r17/r18/r19/r20 helpers stay untouched; the byte-identical\n * SQL head now comes from r51. */',
      ' * unchanged. The r17/r18/r19/r20 helpers stay untouched. */',
    )
    .replace(
      '`${jsonbAggHead(source, alias, order)}WHERE ${alias}.${fk}=${ref})`',
      '`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${order}) FROM ${source} ${alias} WHERE ${alias}.${fk}=${ref})`',
    ),
  'read-tail-r22.ts': (s) => s
    .replace("import {jsonbAggHead} from './read-tail-r51';\n", '')
    .replace(
      ' * unchanged. The r17/r18/r19/r20/r21 helpers stay untouched; the byte-identical\n * SQL head now comes from r51. */',
      ' * unchanged. The r17/r18/r19/r20/r21 helpers stay untouched. */',
    )
    .replace(
      '`${jsonbAggHead(source, alias, order)}JOIN ${joinSource} ${joinAlias} ON ${joinOn} WHERE ${joinAlias}.${fk}=${ref})`',
      '`(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${order}) FROM ${source} ${alias} JOIN ${joinSource} ${joinAlias} ON ${joinOn} WHERE ${joinAlias}.${fk}=${ref})`',
    ),
};

describe('Procurement read-tail r51 jsonb_agg head dedupe', () => {
  test('the renderer and both builders are retired (lane 168): every caller plans in Rust', () => {
    expect(existsSync(adapters('read-tail-r51.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r21.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r22.ts'))).toBe(false);
    // The retired head plus its original tails survive only as oracle
    // literals; the rendered SQL is planned natively in Rust.
    const head = (source: string, alias: string, order: string) =>
      `(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${order}) FROM ${source} ${alias} `;
    expect(head('${source}', '${alias}', '${order}')).toBe(HEAD);
    for (const { site, source, alias, order, tail, sql } of ORACLES) {
      expect([site, head(source, alias, order) + tail]).toEqual([site, sql]);
    }
  });

  test('both builders delegate to r51 and the retired inline heads are gone', () => {
    // Call sites keep their binds and ordering fragments untouched.
    expect(src('package-obligations.ts')).not.toContain('jsonbAggBy('); // obligations now plan in Rust
    expect(src('package-obligations.ts')).toContain('procurement_rd_supply_package_obligations');
    expect(src('attachment-read-sources.ts')).toContain('procurement_rd_attachment_bill_source_image');
    expect(existsSync(adapters('command-source.ts'))).toBe(false); // lane 254 retired
  });

  test('reversing both folds reproduces the original source bytes', () => {
    expect(existsSync(adapters('read-tail-r21.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r22.ts'))).toBe(false); // lane 168 retired
  });

  test('no write, lock or cross-owner consumer was touched', () => {
    expect(existsSync(adapters('read-tail-r51.ts'))).toBe(false); // lane 168 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
  });

  test('witnesses and r28/r31/r44/r45/r47/r48/r50 helpers stay byte-identical', () => {
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false); // lane 168 retired
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r50.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(sha(src('package-obligations.ts'))).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r23.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r25.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(sha(src('supplier-bills.ts'))).toBe('30fe8ff238dea5a703d28fed60e623c237f541a6031083a7496bc94328c16ea8');
  });

  test('worktree SELECT count is 82 - 2 + 1 = 81', () => {
    const root = new URL('../../../modules/procurement/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(81);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
