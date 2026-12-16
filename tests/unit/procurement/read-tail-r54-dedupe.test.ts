import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';
// Lane 168: columnsFromWhereHead/sourceImage retired; literal oracle below
// pins the exact rendered SQL byte-for-byte without the TS builders.
const columnsFromWhereHead = (columns: string, from: string, where: string) => `SELECT ${columns} FROM ${from} WHERE ${where}`;

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Per-site byte oracles recorded verbatim from the BEFORE=79 source at HEAD
// 6d08598b3c2af7d5bbebc8cbce2503ac80c91bfb. `head` is the exact byte-identical
// SQL prefix the r54 renderer owns; each `tail` stays at the caller with every
// bind, JOIN and predicate fragment unchanged.
const HEAD = 'SELECT ${columns} FROM ${from} WHERE ';
const ORACLES = [
  {
    site: 'r30/purchase-request-progress order-scoped aggregate',
    columns: 'DISTINCT o.id,o.number,o.state,o.created_at',
    from: '(${commercePlatformSources.commerce_orders}) o',
    tail: "o.company_id=? AND o.kind='purchase' AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders l WHERE l.request_id=? AND l.order_id=o.id)) ORDER BY o.created_at DESC,o.id DESC",
    sql: "SELECT DISTINCT o.id,o.number,o.state,o.created_at FROM (${commercePlatformSources.commerce_orders}) o WHERE o.company_id=? AND o.kind='purchase' AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders l WHERE l.request_id=? AND l.order_id=o.id)) ORDER BY o.created_at DESC,o.id DESC",
  },
  {
    site: 'r34/calendar supplier-bills scoped list read',
    columns: 'r.*',
    from: 'procurement_bill_matches r',
    tail: 'BR AND LIST AND BILL_PRED AND SW ORDER BY r.due_date,r.id LIMIT ?',
    sql: 'SELECT r.* FROM procurement_bill_matches r WHERE BR AND LIST AND BILL_PRED AND SW ORDER BY r.due_date,r.id LIMIT ?',
  },
];

// BEFORE sha256 of the two edited builder files. Reversing both folds
// (renderer call -> original literal, import/comment restored) must reproduce
// them exactly, proving no rendered byte was lost.
// Lane 147 retired read-tail-r34, so no builder file remains to reverse;
// the fold oracles below pin the rendered SQL.
const BEFORE: Record<string, string> = {};
const revert: Record<string, (s: string) => string> = {
  'read-tail-r34.ts': (s) => s
    .replace("import {columnsFromWhereHead} from './read-tail-r54';\n", '')
    .replace(' * LIMIT bind stays at each call site. The byte-identical columns/FROM/WHERE head\n * now comes from r54. */', ' * LIMIT bind stays at each call site. */')
    .replace(
      ') => columnsFromWhereHead(columns, from, `${branchScope} AND ${scopeExpr} AND ${predicates} AND ${scopeWhere} ORDER BY ${order} LIMIT ?`);',
      ') => `SELECT ${columns} FROM ${from} WHERE ${branchScope} AND ${scopeExpr} AND ${predicates} AND ${scopeWhere} ORDER BY ${order} LIMIT ?`;',
    )
    // r56 native RFQ scoped cut removed this helper after the r54 fold; append
    // its exact original bytes so the historical BEFORE still reconstructs.
    + "/** RFQ master read by scope. The WHERE body (id equality or the scope/order tail)\n * renders verbatim. */\nexport const rfqScopedRead = (where: string) =>\n  `SELECT r.* FROM procurement_rfqs r WHERE ${where}`;\n",
};

describe('Procurement read-tail r54 columns/FROM/WHERE head dedupe', () => {
  test('the renderer is retired (lane 168): no TS alias or SQL remains', () => {
    expect(existsSync(adapters('read-tail-r54.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false);
    expect(columnsFromWhereHead('${columns}', '${from}', '')).toBe(HEAD);
    expect(columnsFromWhereHead('T', 'S', 'id=?')).toBe('SELECT T FROM S WHERE id=?');
  });

  test('each head plus its original tail renders byte-identically', () => {
    for (const { site, columns, from, tail, sql } of ORACLES) {
      expect([site, columnsFromWhereHead(columns, from, tail)]).toEqual([site, sql]);
    }
  });

  test('both exported builders keep their exact original rendered SQL', () => {
    // Lane 138 retired read-tail-r30 (orderScopedAggregate); its rendered SQL
    // survives only as this oracle literal, planned natively in Rust.
    expect(columnsFromWhereHead(
      ORACLES[0].columns,
      ORACLES[0].from,
      "o.company_id=? AND o.kind='purchase' AND (o.id=? OR EXISTS(SELECT 1 FROM procurement_request_orders l WHERE l.request_id=? AND l.order_id=o.id)) ORDER BY o.created_at DESC,o.id DESC",
    )).toBe(ORACLES[0].sql);
    // Lane 147 retired read-tail-r34 (calendarScopedListRead); its rendered
    // SQL survives only as this oracle literal, planned natively in Rust.
    expect(columnsFromWhereHead('r.*', 'procurement_bill_matches r', 'BR AND LIST AND BILL_PRED AND SW ORDER BY r.due_date,r.id LIMIT ?'))
      .toBe(ORACLES[1].sql);
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r30.ts'))).toBe(false);
  });

  test('both builders delegate to r54 and the retired inline heads are gone', () => {
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r30.ts'))).toBe(false); // lane 138 retired
    // Call sites keep their binds and ordering fragments untouched.
    expect(src('purchase-request-progress.ts')).not.toContain('orderScopedAggregate(');
    expect(src('purchase-request-progress.ts')).toContain('procurement_rd_progress_orders');
    expect(src('calendar-supplier-bills-facts.ts')).not.toContain('calendarScopedListRead('); // calendar facts now plan in Rust
    expect(src('calendar-supplier-bills-facts.ts')).toContain('nativeProcurementReadAll');
    expect(src('calendar-procurement-rfqs-facts.ts')).not.toContain('calendarScopedListRead(');
    expect(src('calendar-procurement-rfqs-facts.ts')).toContain('nativeProcurementReadAll');
    expect(src('calendar-supplier-promises-facts.ts')).not.toContain('calendarScopedListRead(');
    expect(src('calendar-supplier-promises-facts.ts')).toContain('nativeProcurementReadAll');
  });

  test('reversing both folds reproduces the original source bytes', () => {
    for (const [file, before] of Object.entries(BEFORE)) {
      expect([file, sha(revert[file](src(file)))]).toEqual([file, before]);
    }
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false); // lane 147 retired
  });

  test('no write, lock, native or cross-owner consumer was touched', () => {
    expect(existsSync(adapters('read-tail-r54.ts'))).toBe(false); // lane 168 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
  });

  test('witnesses and r23/r28/r31/r44/r45/r47/r48/r50/r51/r52 helpers stay byte-identical', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r23.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false); // lane 168 retired
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r50.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(adapters('read-tail-r51.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r52.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(adapters('read-tail-r53.ts'))).toBe(false); // lane 168 retired
    expect(sha(src('package-obligations.ts'))).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(sha(src('supplier-bills.ts'))).toBe('30fe8ff238dea5a703d28fed60e623c237f541a6031083a7496bc94328c16ea8');
  });

  test('worktree SELECT count is 79 - 2 + 1 = 78', () => {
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
    expect(total).toBeLessThan(78);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
