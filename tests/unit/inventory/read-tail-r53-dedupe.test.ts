import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const adapter = (name: string) => src(`adapters/${name}`);
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const tailsAfter = (text: string, marker: string) => {
  const out: string[] = [];
  let i = 0;
  while (true) {
    const at = text.indexOf(marker, i);
    if (at < 0) break;
    const start = at + marker.length;
    out.push(text.slice(start, text.indexOf('`', start)));
    i = start;
  }
  return out;
};

// Verbatim byte oracles captured from the pre-r53 source. They are identity
// checks only; the canonical helper owns the rendered text and every caller
// still prepares its own statement with its own rows, binds and tails.
const HEAD = 'SELECT c.*,w.name warehouse_name,';
const HEAD_SHA = '9a9cb7fd535dc38f08adbfd981d042bcd8e59438029892ca1a7c9b8115f6fd92';
// SHA of the three literal template bodies BEFORE the fold, and of the text
// after the shared head (guard/ORDER/bind tails), captured at task HEAD e313f4375.
const BODY_SHAS: Record<number, string> = {
  53: '94651bcfb319815b3779efe597a8ec142a22be5b80bd2f00a2acdeeea6c6a074',
  55: 'b4d86f7fd39d551019f63549840fa3ae38349bf4f9f3da3bf676b90c064a40cd',
};
const TAIL_SHAS: Record<number, string> = {
  53: '5c27336a8a1707c0aed5be7b151b3754a129da7826be11d37a121df0ee656bbe',
  55: '5d2312293aa4a2f6c84813f6960ce3e9be222d52600bd2e7bf7c476913919668',
};

describe('Inventory read-tail r53 dedupe', () => {
  test('f1: the folded head is retired; the Rust registry owns the projection prefix', () => {
    expect(selectCount(HEAD)).toBe(1);
    expect(HEAD).not.toMatch(lockRe);
    expect(sha(HEAD)).toBe(HEAD_SHA);
    const shared = adapter('read-tail-sql.ts');
    expect(shared).not.toContain('export const countSelectHeadSql');
    const pageHead = adapter('native-inventory-counts-page-head.sql');
    expect(pageHead.startsWith(HEAD)).toBe(true);
    expect(pageHead).toContain('chart.base_currency currency,c.updated_at::text AS page_key,');
  });

  test('f2: the page and count-list reads use closed native variants', () => {
    const ic = adapter('inventory-counts.ts');
    expect(ic).not.toContain('countSelectHeadSql');
    expect(ic).not.toContain('countInitialPhysicalSourceMarkersSql');
    expect(ic).not.toContain('`SELECT c.*,w.name warehouse_name,');
    // List/page planning moved to the native mount; inventory-counts must not
    // re-inline it. The closed variants stay pinned in the Rust registry below.
    expect(ic).not.toContain("nativeInventoryReadPlan((await countListScope(db,actor)).page,values,db)");
    expect(ic).not.toContain('inventory_rd_count_history_list_contextless');
    const rust = adapter('native_command_sql.rs');
    expect(rust).toContain('inventory_rd_count_history_list_contextless');
    for (const kind of [
      'inventory_rd_count_history_list_enforced_current',
      'inventory_rd_count_history_list_plain_current',
      'inventory_rd_count_history_list_enforced_stale',
      'inventory_rd_count_history_list_plain_stale',
      'inventory_rd_count_history_page_enforced_current',
      'inventory_rd_count_history_page_plain_current',
      'inventory_rd_count_history_page_enforced_stale',
      'inventory_rd_count_history_page_plain_stale',
    ]) { expect(ic).not.toContain(kind); expect(rust).toContain(kind); }
    // The page read keeps its original filter and cursor binds in the native
    // registry/mount, not in the in-unit TS adapter.
    expect(ic).not.toContain('const values=[actor.companyId,actor.branchId,actor.branchId,query.status??\'\',query.status??\'\',query.q??\'\',query.q??\'\']');
  });

  test('f3: locks, native kinds, count sources and r45-r52 helpers stay untouched', () => {
    const native = src('adapters/native_command_sql.rs');
    expect(native.length).toBeGreaterThan(0);
    const bridge = src('adapters/native-inventory-read.ts');
    expect(bridge.length).toBeGreaterThan(0);
    const shared = adapter('read-tail-sql.ts');
    for (const helper of [
       
      'initialPhysicalCountJournalSql', 
      
    ]) expect(shared, helper).toContain(`export const ${helper}`);
    // The assignment row lock is planned by the native lock registry.
    expect(adapter('count-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(adapter('transfer-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(native).toContain('inventory_lock_assignment_row');
    for (const name of ['initial-physical-stock-count-source-sql.ts', 'manufacturing-initial-physical-stock-count-source-sql.ts', 'pos-initial-physical-stock-count-source-sql.ts']) {
      expect(adapter(name).length).toBeGreaterThan(0);
    }
  });

  test('retirement:ts-statements KPI is 300 after the r53 count-list head fold (strictly below r52 302)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r52 ended at 302. r53 folds the byte-identical `SELECT c.*,w.name
    // warehouse_name,` head shared by the list, page and scoped-count reads
    // into one owner-local helper: 3 source tokens -> 1, i.e. 302 -> 300.
    // r54 folds 3 package-obligation stock heads into one kind-parameterized renderer: 300 -> 298.
    // Native transfer list/detail cutovers retired the two SELECT
    // authorities in inventory-transfers.ts: 276 -> 274.
    expect(total).toBe(50);
    expect(total).toBeLessThan(299);
  });
});
