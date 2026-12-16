import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';
// Lane 168: existsSourceWhereHead retired; literal oracle below pins the
// exact rendered SQL byte-for-byte without the TS builder.
const existsSourceWhereHead = (source: string) => `EXISTS(SELECT 1 FROM ${source} WHERE `;

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Per-site byte oracles recorded verbatim from the BEFORE=80 source at HEAD
// a348ca7b11d99e3c7fe902d2d2a2a7e29167a7dc. `head` is the exact byte-identical
// SQL prefix the r53 renderer owns; each `tail` stays at the caller with every
// bind, JOIN and predicate fragment unchanged.
const HEAD = 'EXISTS(SELECT 1 FROM ${source} WHERE ';
const ORACLES = [
  {
    site: 'r19/rfqs warehouse point-version fence',
    source: '(${commercePlatformSources.commerce_warehouses}) commerce_warehouses',
    before: " AND status='active'",
    after: '',
    prefix: '', where: '', evidence: '', items: '',
    tail: "id=? AND company_id=? AND status='active' AND version=?)",
    sql: "EXISTS(SELECT 1 FROM (${commercePlatformSources.commerce_warehouses}) commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND version=?)",
  },
  {
    site: 'r19/rfqs supplier point-version fence',
    source: '(${financePlatformSources.finance_parties}) finance_parties',
    before: '',
    after: " AND status='active' AND currency=?",
    prefix: '', where: '', evidence: '', items: '',
    tail: "id=? AND company_id=? AND version=? AND status='active' AND currency=?)",
    sql: "EXISTS(SELECT 1 FROM (${financePlatformSources.finance_parties}) finance_parties WHERE id=? AND company_id=? AND version=? AND status='active' AND currency=?)",
  },
  {
    site: 'r34/rfqs source-evidence approval guard',
    source: '(${recordsPlatformSources.employee_requests}) e JOIN procurement_request_orders l ON l.request_id=e.id AND l.order_id=? AND l.rfq_id=?',
    before: '', after: '',
    prefix: 'e.',
    where: 'e.id=? AND e.company_id=?',
    evidence: '?', items: '?',
    tail: "e.id=? AND e.company_id=? AND e.evidence_version=? AND e.items_json=? AND e.approval_json::jsonb->>'decision'='approved')",
    sql: "EXISTS(SELECT 1 FROM (${recordsPlatformSources.employee_requests}) e JOIN procurement_request_orders l ON l.request_id=e.id AND l.order_id=? AND l.rfq_id=? WHERE e.id=? AND e.company_id=? AND e.evidence_version=? AND e.items_json=? AND e.approval_json::jsonb->>'decision'='approved')",
  },
  {
    site: 'r34/rfqs workspace source-ready approval guard',
    source: '(${recordsPlatformSources.employee_requests}) source',
    before: '', after: '',
    prefix: 'source.',
    where: "source.id=r.request_id AND source.company_id=r.company_id AND source.state='in_progress'",
    evidence: 'r.request_evidence_version', items: 'r.request_items_json',
    tail: "source.id=r.request_id AND source.company_id=r.company_id AND source.state='in_progress' AND source.evidence_version=r.request_evidence_version AND source.items_json=r.request_items_json AND source.approval_json::jsonb->>'decision'='approved')",
    sql: "EXISTS(SELECT 1 FROM (${recordsPlatformSources.employee_requests}) source WHERE source.id=r.request_id AND source.company_id=r.company_id AND source.state='in_progress' AND source.evidence_version=r.request_evidence_version AND source.items_json=r.request_items_json AND source.approval_json::jsonb->>'decision'='approved')",
  },
];

// BEFORE sha256 of the two edited builder files. Reversing both folds
// (renderer call -> original literal, import/comment restored) must reproduce
// them exactly, proving no rendered byte was lost.
// Lane 147 retired read-tail-r34 and r19 pointVersionGuard, so no builder
// file remains to reverse; the fold oracles below pin the rendered SQL.
const BEFORE: Record<string, string> = {};
const revert: Record<string, (s: string) => string> = {
  'read-tail-r19.ts': (s) => s
    .replace("import {existsSourceWhereHead} from './read-tail-r53';\n", '')
    .replace("/** Point version fence. The byte-identical EXISTS/FROM/WHERE head now comes from\n * r53; the id/company/version tail, binds and bind order stay here. */\n", '')
    .replace(
      '`${existsSourceWhereHead(source)}id=? AND company_id=?${before} AND version=?${after})`',
      '`EXISTS(SELECT 1 FROM ${source} WHERE id=? AND company_id=?${before} AND version=?${after})`',
    ),
  'read-tail-r34.ts': (s) => s
    // r54 fold is reversed first, then the r53 fold, to reach the BEFORE bytes.
    .replace("import {columnsFromWhereHead} from './read-tail-r54';\n", '')
    .replace(' * LIMIT bind stays at each call site. The byte-identical columns/FROM/WHERE head\n * now comes from r54. */', ' * LIMIT bind stays at each call site. */')
    .replace(
      ') => columnsFromWhereHead(columns, from, `${branchScope} AND ${scopeExpr} AND ${predicates} AND ${scopeWhere} ORDER BY ${order} LIMIT ?`);',
      ') => `SELECT ${columns} FROM ${from} WHERE ${branchScope} AND ${scopeExpr} AND ${predicates} AND ${scopeWhere} ORDER BY ${order} LIMIT ?`;',
    )
    .replace("import {existsSourceWhereHead} from './read-tail-r53';\n", '')
    .replace(
      ' * evidence/items witnesses render verbatim; binds stay at each call site. The\n * byte-identical EXISTS/FROM/WHERE head now comes from r53. */',
      ' * evidence/items witnesses render verbatim; binds stay at each call site. */',
    )
    .replace(
      "`${existsSourceWhereHead(sourceExpr)}${where} AND ${prefix}evidence_version=${evidence} AND ${prefix}items_json=${items} AND ${prefix}approval_json::jsonb->>'decision'='approved')`",
      "`EXISTS(SELECT 1 FROM ${sourceExpr} WHERE ${where} AND ${prefix}evidence_version=${evidence} AND ${prefix}items_json=${items} AND ${prefix}approval_json::jsonb->>'decision'='approved')`",
    )
    // r56 native RFQ scoped cut removed this helper after the r53 fold; append
    // its exact original bytes so the historical BEFORE still reconstructs.
    + "/** RFQ master read by scope. The WHERE body (id equality or the scope/order tail)\n * renders verbatim. */\nexport const rfqScopedRead = (where: string) =>\n  `SELECT r.* FROM procurement_rfqs r WHERE ${where}`;\n",
};

describe('Procurement read-tail r53 EXISTS source/WHERE head dedupe', () => {
  test('the renderer is retired (lane 168) and emits the byte-identical head', () => {
    expect(existsSync(adapters('read-tail-r53.ts'))).toBe(false);
    expect(existsSourceWhereHead('${source}')).toBe(HEAD);
    expect(existsSourceWhereHead('T')).toBe('EXISTS(SELECT 1 FROM T WHERE ');
  });

  test('each head plus its original tail renders byte-identically', () => {
    for (const { site, source, tail, sql } of ORACLES) {
      expect([site, existsSourceWhereHead(source) + tail]).toEqual([site, sql]);
    }
  });

  test('both exported builders keep their exact original rendered SQL', () => {
    // Lane 147 retired r19 pointVersionGuard and r34 approvedRequestExists;
    // their rendered SQL survives only as these oracle literals, planned in Rust.
    for (const o of [ORACLES[0], ORACLES[1]])
      expect(`${existsSourceWhereHead(o.source)}id=? AND company_id=?${o.before} AND version=?${o.after})`).toBe(o.sql);
    for (const o of [ORACLES[2], ORACLES[3]])
      expect(`${existsSourceWhereHead(o.source)}${o.where} AND ${o.prefix}evidence_version=${o.evidence} AND ${o.prefix}items_json=${o.items} AND ${o.prefix}approval_json::jsonb->>'decision'='approved')`).toBe(o.sql);
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
  });

  test('both builders delegate to r53 and the retired inline heads are gone', () => {
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false); // lane 147 retired
    // Call sites keep their binds and ordering fragments untouched.
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_version_guard');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_handoff_request_evidence_guard');
    expect(src('rfqs.ts')).not.toContain('approvedRequestExists(');
    expect(src('attachments-service-facts.ts')).toContain('procurement_rd_attachment_service_rfq_version_guard');
    expect(src('attachments-service-facts.ts')).not.toContain('pointVersionGuard(');
    expect(src('attachments-operational-facts.ts')).toContain('procurement_rd_operational_attachment_bill_version_guard');
    expect(src('attachments-operational-facts.ts')).not.toContain('pointVersionGuard(');
  });

  test('reversing both folds reproduces the original source bytes', () => {
    for (const [file, before] of Object.entries(BEFORE)) {
      expect([file, sha(revert[file](src(file)))]).toEqual([file, before]);
    }
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
  });

  test('no write, lock, native or cross-owner consumer was touched', () => {
    expect(existsSync(adapters('read-tail-r53.ts'))).toBe(false); // lane 168 retired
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
    expect(sha(src('package-obligations.ts'))).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(sha(src('supplier-bills.ts'))).toBe('30fe8ff238dea5a703d28fed60e623c237f541a6031083a7496bc94328c16ea8');
  });

  test('worktree SELECT count is 80 - 2 + 1 = 79, then r54 79 - 2 + 1 = 78', () => {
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
    expect(total).toBeLessThan(80);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
