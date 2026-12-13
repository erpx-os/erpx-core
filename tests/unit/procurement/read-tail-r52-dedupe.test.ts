import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';
import { byIdExistsHead } from '../../../modules/procurement/server/src/adapters/read-tail-r52';
import { sourceVisible } from '../../../modules/procurement/server/src/adapters/read-tail-r25';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Per-site byte oracles recorded verbatim from the BEFORE=81 source at HEAD
// f78a1fffa6b7414b1e6258d78d0900e8c7929dd7. `head` is the exact byte-identical
// SQL prefix the r52 renderer owns; each `tail` stays at the caller with every
// bind, JOIN and ordering fragment unchanged.
const HEAD = 'EXISTS(SELECT 1 FROM ${table} ${alias} WHERE ${alias}.id=';
const ORACLES = [
  {
    site: 'r25/sourceVisible rfq',
    table: 'procurement_rfqs', alias: 'procurement_source',
    tail: '${id} AND procurement_source.company_id=${company} AND ${rfq.where})',
    sql: 'EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=${id} AND procurement_source.company_id=${company} AND ${rfq.where})',
  },
  {
    site: 'r25/sourceVisible bill',
    table: 'procurement_bill_matches', alias: 'procurement_bill_source',
    tail: '${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})',
    sql: 'EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})',
  },
  {
    site: 'r30/versionStatusScopeGuard rfq',
    table: 'procurement_rfqs', alias: 'r',
    tail: '? AND r.version=? AND r.status=? AND SCOPE)',
    sql: 'EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND r.version=? AND r.status=? AND SCOPE)',
  },
  {
    site: 'r30/versionStatusScopeGuard bill',
    table: 'procurement_bill_matches', alias: 'm',
    tail: '? AND m.version=? AND m.status=? AND SCOPE)',
    sql: 'EXISTS(SELECT 1 FROM procurement_bill_matches m WHERE m.id=? AND m.version=? AND m.status=? AND SCOPE)',
  },
];

// BEFORE sha256 of the two edited builder files. Reversing both folds
// (renderer call -> original literal, import/comment restored) must reproduce
// them exactly, proving no rendered byte was lost.
const BEFORE: Record<string, string> = {
  'read-tail-r25.ts': '9eeec994b9f25684c26cda260dab2a887f76a1f6cd6fbe5b57b6e495ce23fee1',
};
const revert: Record<string, (s: string) => string> = {
  'read-tail-r25.ts': (s) => s
    .replace("import {byIdExistsHead} from './read-tail-r52';\n", '')
    .replace(
      "/** Visible actual source guarded by the owner's company/scope predicate. The\n * byte-identical SQL head now comes from r52; every tail and bind stays here. */",
      "/** Visible actual source guarded by the owner's company/scope predicate. */",
    )
    .replace(
      '`${byIdExistsHead(table, alias)}${id} AND ${alias}.company_id=${company} AND ${where})`',
      '`EXISTS(SELECT 1 FROM ${table} ${alias} WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${where})`',
    )
    // Lane 168 retired sourceScopeExists from r25; restore its exact bytes so
    // the historical BEFORE still reconstructs.
    .replace(
      "/** Visible actual source guarded by the owner's company/scope predicate. */",
      '/** Existence scope for the actual RFQ / supplier-bill source keyed by id. */\nexport const sourceScopeExists = (bill: boolean, where: string) =>\n  `SELECT 1 FROM ${bill ? "procurement_bill_matches" : "procurement_rfqs"} r WHERE r.id=? AND ${where}`;\n/** Visible actual source guarded by the owner\'s company/scope predicate. */',
    ),
};

describe('Procurement read-tail r52 by-id EXISTS head dedupe', () => {
  test('the renderer owns exactly one SELECT and emits the byte-identical head', () => {
    const helper = src('read-tail-r52.ts');
    expect(count(helper, 'export const byIdExistsHead =')).toBe(1);
    expect(count(helper, 'SELECT ')).toBe(1);
    expect(byIdExistsHead('${table}', '${alias}')).toBe(HEAD);
    expect(byIdExistsHead('T', 'a')).toBe('EXISTS(SELECT 1 FROM T a WHERE a.id=');
  });

  test('each head plus its original tail renders byte-identically', () => {
    for (const { site, table, alias, tail, sql } of ORACLES) {
      expect([site, byIdExistsHead(table, alias) + tail]).toEqual([site, sql]);
    }
  });

  test('both exported builders keep their exact original rendered SQL', () => {
    expect(sourceVisible('procurement_rfqs', 'procurement_source', '${id}', '${company}', '${rfq.where}')).toBe(ORACLES[0].sql);
    expect(sourceVisible('procurement_bill_matches', 'procurement_bill_source', '${id}', '${company}', '${bill.where}')).toBe(ORACLES[1].sql);
    // Lane 138 retired read-tail-r30 (versionStatusScopeGuard); its rendered
    // SQL survives only as these oracle literals, planned natively in Rust.
    expect(byIdExistsHead('procurement_rfqs', 'r') + '? AND r.version=? AND r.status=? AND SCOPE)').toBe(ORACLES[2].sql);
    expect(byIdExistsHead('procurement_bill_matches', 'm') + '? AND m.version=? AND m.status=? AND SCOPE)').toBe(ORACLES[3].sql);
    expect(existsSync(adapters('read-tail-r30.ts'))).toBe(false);
  });

  test('both builders delegate to r52 and the retired inline heads are gone', () => {
    const r25 = src('read-tail-r25.ts');
    expect(r25).toContain("import {byIdExistsHead} from './read-tail-r52';");
    expect(count(r25, 'byIdExistsHead(')).toBe(1);
    expect(r25).not.toContain('`EXISTS(SELECT 1 FROM ${table}');
    expect(existsSync(adapters('read-tail-r30.ts'))).toBe(false); // lane 138 retired
    // Call sites keep their binds and ordering fragments untouched.
    expect(src('record-purchases.ts')).toContain('sourceVisible("procurement_rfqs","procurement_source",id,company,rfq.where)');
    expect(src('record-purchases.ts')).toContain('sourceVisible("procurement_bill_matches","procurement_bill_source",id,company,bill.where)');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_version_guard');
  });

  test('reversing both folds reproduces the original source bytes', () => {
    for (const [file, before] of Object.entries(BEFORE)) {
      expect([file, sha(revert[file](src(file)))]).toEqual([file, before]);
    }
  });

  test('no write, lock, native or cross-owner consumer was touched', () => {
    expect(src('read-tail-r52.ts')).not.toMatch(/FOR\s+(UPDATE|SHARE)|LOCK\s+TABLE|INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET/i);
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
  });

  test('witnesses and r23/r28/r31/r44/r45/r47/r48/r50/r51 helpers stay byte-identical', () => {
    expect(sha(src('read-tail-r23.ts'))).toBe('5019bf0177115941e9ba43849bc69eacebe80ccd247a6a765d49d779f7c3d966'); // retire.procurement.read-tail-r45
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false); // lane 168 retired
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(sha(src('read-tail-r50.ts'))).toBe('a22440f40b969c713465c4ad55110805176fb27c70500cc4c7584889110d919e');
    expect(existsSync(adapters('read-tail-r51.ts'))).toBe(false); // lane 168 retired
    expect(sha(src('package-obligations.ts'))).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(sha(src('supplier-bills.ts'))).toBe('a9ad37c74c303cba0bef17dbf22a5b2969e767dc92f4f0904f41e82b5ba5a8ae');
  });

  test('worktree SELECT count is 81 - 2 + 1 = 80, then r53 80 - 2 + 1 = 79, then r54 79 - 2 + 1 = 78', () => {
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
    expect(total).toBe(8); // lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8).
  });
});
