import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const shared = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? read('followup-source-sql.ts') : ''; // lane400 retired
const followups = read('followups.rs');
const purchases = read('followup-purchases.ts');
const evidence = read('executive-followup-evidence-sources.ts');

function rustSql(constant: string): string {
  const at = registry.indexOf(`const ${constant}: &str`);
  expect(at).toBeGreaterThanOrEqual(0);
  const start = registry.indexOf('"', at) + 1;
  expect(start).toBeGreaterThan(0);
  const end = registry.indexOf('";', start);
  expect(end).toBeGreaterThan(at);
  return registry.slice(start, end).replace(/\\"/g, '"');
}

const families = [
  ['clock', 'SQL_CLOCK_NOW_MS', 'sales_rd_clock_now_ms', 71, 'c73656211aef39055a3da29f7d5e9f76d2aac05eb690b205fad82a6759ba60d9'],
  ['evidence', 'SQL_FOLLOWUP_EVIDENCE_PREFIX', 'sales_rd_followup_evidence_prefix', 94, '925fd363cdbc62dccc93cc03999ff598f6eb202f1ee26de719b9bb3a00a7ae59'],
  ['metric', 'SQL_FOLLOWUP_METRIC_PREFIX', 'sales_rd_followup_metric_prefix', 78, '6b7e54fef4405dfbf9ac40effae086a674e26d5be9bc2845bda473a26e4696a1'],
] as const;

describe('native Sales SQL fragments', () => {
  test.each(families)('%s fragment is byte-identical and allow-listed', (_name, constant, kind, length, hash) => {
    const sql = rustSql(constant);
    expect(sql).toHaveLength(length);
    expect(createHash('sha256').update(sql).digest('hex')).toBe(hash);
    expect((sql.match(/\?/g) ?? []).length).toBe(0);
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain('bind_count: 0,');
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  test('TS composers use the planned fragments with no SQL mirror', () => {
    expect(shared).not.toContain('export const clockNowMs=');
    expect(shared).not.toContain('export const followupEvidencePrefix=');
    expect(shared).not.toContain('export const followupMetricPrefix=');
    expect(followups).not.toContain("nativeSalesPlan('sales_rd_followup_evidence_prefix',[])");
    expect(evidence).not.toContain("nativeSalesPlan('sales_rd_followup_evidence_prefix',[])");
    expect(evidence).toContain('salesFollowupMetricSource(db,actor)');
    expect(evidence).not.toContain('SALES_RD_FOLLOWUP_EVIDENCE_PREFIX');
    expect(purchases).not.toContain('nativeSalesPlan(SALES_RD_FOLLOWUP_METRIC_PREFIX,[])');
    expect(followups).not.toContain('${evidencePrefix}');
    expect(evidence).toContain("'sales_rd_followup_evidence_purchase_read' : 'sales_rd_followup_evidence_purchase_deny'");
    expect(evidence).toContain("'sales_rd_followup_evidence_true'");
    expect(evidence).toContain('nativeSalesReadRows<Row>(kind, [...args, ...purchase.args, id, from, to, beforeDate])');
    expect(evidence).not.toContain('${evidencePrefix}');
    expect(purchases).not.toContain('${(await nativeSalesPlan(SALES_RD_FOLLOWUP_METRIC_PREFIX,[])).sql}');
  });
});

// Family-10 (OCW930): fragment/superseded wire kinds with zero production
// callers whose SQL text is fully inlined in live reads fail closed at
// command-plan/read-execute; their constants stay #[cfg(test)] byte oracles.
const retiredKinds = [
  ['RD_PRICING_LIST_BY_ID', 'sales_rd_pricing_list_by_id', 'SQL_PRICING_LIST_BY_ID'],
  ['RD_CALENDAR_JSONB_MEMBER', 'sales_rd_calendar_jsonb_member', 'SQL_CALENDAR_JSONB_MEMBER'],
  ['RD_CALENDAR_OWNER_MEMBER', 'sales_rd_calendar_owner_member', 'SQL_CALENDAR_OWNER_MEMBER'],
  ['RD_FOLLOWUP_ORDERS', 'sales_rd_followup_orders', 'SQL_FOLLOWUP_ORDERS'],
  ['RD_PURCHASE_PROJECTION_C_READ', 'sales_rd_purchase_projection_c_read', 'SQL_PURCHASE_PROJECTION_C_READ'],
  ['RD_PURCHASE_PROJECTION_C_DENY', 'sales_rd_purchase_projection_c_deny', 'SQL_PURCHASE_PROJECTION_C_DENY'],
  ['RD_PURCHASE_PROJECTION_FP_READ', 'sales_rd_purchase_projection_fp_read', 'SQL_PURCHASE_PROJECTION_FP_READ'],
  ['RD_PURCHASE_PROJECTION_FP_DENY', 'sales_rd_purchase_projection_fp_deny', 'SQL_PURCHASE_PROJECTION_FP_DENY'],
  ['RD_CRM_ASSIGNMENT_PLAIN', 'sales_rd_crm_assignment_plain', 'SQL_CRM_ASSIGNMENT_PLAIN'],
  ['RD_CRM_ASSIGNMENT_ALIASED', 'sales_rd_crm_assignment_aliased', 'SQL_CRM_ASSIGNMENT_ALIASED'],
  ['RD_OWNER_NAME_PROJECTION', 'sales_rd_owner_name_projection', 'SQL_OWNER_NAME_PROJECTION'],
  ['RD_CLOCK_NOW_MS', 'sales_rd_clock_now_ms', 'SQL_CLOCK_NOW_MS'],
  ['RD_FOLLOWUP_EVIDENCE_PREFIX', 'sales_rd_followup_evidence_prefix', 'SQL_FOLLOWUP_EVIDENCE_PREFIX'],
  ['RD_FOLLOWUP_METRIC_PREFIX', 'sales_rd_followup_metric_prefix', 'SQL_FOLLOWUP_METRIC_PREFIX'],
] as const;

describe('native Sales read family-10 retired fragment wire kinds', () => {
  const readsAt = registry.indexOf('const READS');
  const readsSection = registry.slice(readsAt, registry.indexOf('];', readsAt));

  test('READS drops from 56 to 55 with no retired kind registered', () => {
    expect(readsAt).toBeGreaterThanOrEqual(0);
    expect((readsSection.match(/READ_[A-Z0-9_]+,/g) ?? []).length).toBe(55);
    for (const [rd, kind] of retiredKinds) {
      expect(readsSection).not.toContain(`READ_${rd.slice(3)}`);
      expect(registry).toContain(`"${kind}"`);
      expect(registry).toContain(`#[cfg(test)]\npub const ${rd}:`);
    }
  });

  test.each(retiredKinds)('%s oracle text is inlined in at least one live read', (_rd, _kind, sql) => {
    const marker = `const ${sql}: &str =`;
    const at = registry.indexOf(marker);
    const start = registry.indexOf('"', at + marker.length);
    const end = registry.indexOf('";', start + 1);
    const raw = registry.slice(start + 1, end);
    expect(raw.length).toBeGreaterThan(0);
    const occurrences = registry.split(raw).length - 1;
    expect(occurrences).toBeGreaterThanOrEqual(2);
  });

  // Family-12 (retire.sales.next-read-family-12): the caller-less
  // unfiltered pricing items kind leaves READS under the fam10 oracle
  // pattern. Its SQL is unique (not inlined twice), so it stays out of
  // the retiredKinds table above; occurrences are counted on the
  // terminated literal, which the products successor does not share.
  test('family-12 retired pricing items kind is a cfg(test) oracle absent from READS', () => {
    expect(readsSection).not.toContain('READ_PRICING_ITEMS_BY_LIST,');
    expect(readsSection).toContain('READ_PRICING_ITEMS_BY_LIST_PRODUCTS,');
    expect(registry).toContain('#[cfg(test)]\npub const RD_PRICING_ITEMS_BY_LIST:');
    expect(registry).toContain('#[cfg(test)]\nconst SQL_PRICING_ITEMS_BY_LIST:');
    expect(registry).toContain('"sales_rd_pricing_items_by_list"');
    const sql = 'SELECT * FROM sales_price_list_items WHERE price_list_id=?';
    expect(registry.split(`"${sql}";`).length - 1).toBe(1);
  });

  test('family-12 retained fragments and guard stay registered plan-only', () => {
    for (const read of [
      'READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ',
      'READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY',
      'READ_FOLLOWUP_SOURCE_SCOPE_STAFF_READ',
      'READ_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY',
      'READ_FOLLOWUP_SOURCE_SCOPE_INBOX_READ',
      'READ_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY',
      'READ_FOLLOWUP_GUARD',
    ]) expect(readsSection).toContain(read);
  });

  test('live scope clauses and executive variants stay registered', () => {
    for (const read of [
      'READ_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ',
      'READ_FOLLOWUP_SOURCE_SCOPE_STAFF_READ',
      'READ_FOLLOWUP_SOURCE_SCOPE_INBOX_READ',
      'READ_EXECUTIVE_SEARCH_PROJECTION_QUERY_CURSOR',
      'READ_EXECUTIVE_SEARCH_SOURCE_QUERY_CURSOR',
    ]) expect(readsSection).toContain(read);
  });
});
