import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  singleCountLineMarkerSql,
} from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const src = (name: string) => readFileSync(new URL(`../../../modules/inventory/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('Inventory read-tail r11 byte-identical dedupe', () => {
  test('canonical literals own the exact shared text, read-only', () => {
    expect(singleCountLineMarkerSql).toBe('(SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1');
    for (const sql of [singleCountLineMarkerSql]) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });

  test('warehouse-product sum is retired to the native executive reads', () => {
    const main = src('executive-main-evidence-sources.ts');
    const metric = src('executive-metric-projections.ts');
    for (const [name, text] of [['executive-main-evidence-sources.ts', main], ['executive-metric-projections.ts', metric]] as const) {
      expect(text.match(/reservedWarehouseProductQtySql/g) ?? [], name).toHaveLength(0);
    }
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('export const reservedWarehouseProductQtySql');
    expect(main).toContain('inventory_rd_executive_available_stock_search');
    expect(main).not.toContain('availableStockPositions');
  });

  test('single-count-line marker has one owner literal and four callers', () => {
    const owners = [
      'initial-physical-stock-count-source-sql.ts',
      'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts',
      'service-initial-physical-stock-count-source-sql.ts',
    ];
    for (const name of owners) {
      const text = src(name);
      expect(text, name).not.toContain(singleCountLineMarkerSql);
      expect(text.match(/singleCountLineMarkerSql/g) ?? [], name).toHaveLength(2);
    }
    expect(src('read-tail-sql.json').split(singleCountLineMarkerSql)).toHaveLength(2); // fam8 W154: literal lives in the JSON contract
  });

  test('posted-count journal tail is one contract literal composed three times', () => {
    const text = src('finance-record-sources.ts');
    expect(text.match(/initialPhysicalCountJournalSql\([^)]*initialPhysicalCountJournalTail/g) ?? []).toHaveLength(3); // fam7 JSON contract W1157: tail arg composed at the three posted variants
    const tail = ' WHERE c.net_value_minor>0 AND c.net_value_minor=(SELECT sum(line.counted_value_minor-line.snapshot_value_minor) FROM inventory_count_lines line WHERE line.count_id=c.id)';
    expect(src('finance-record-head-sources.json').split(tail)).toHaveLength(2);
  });

  test('manufacturing posting-state read uses the native kind, no local SQL', () => {
    const text = src('manufacturing-posting-setup-sources.ts');
    expect(text).toContain('inventory_rd_pos_startup_inventory_state');
    expect(text).not.toContain('SELECT EXISTS(SELECT 1 FROM inventory_counts');
  });
});
