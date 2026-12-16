import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  countInitialMarkedExistsSql,
  initialPhysicalCountJournalSql,
} from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const src = (name: string) => readFileSync(new URL(`../../../modules/inventory/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('Inventory read-tail r14 byte-identical dedupe', () => {
  test('canonical fragments own the exact shared text and stay read-only', () => {
    expect(countInitialMarkedExistsSql('ROWS', 'ID')).toBe('EXISTS(SELECT 1 FROM (ROWS) initial_marker WHERE initial_marker.id=ID)');
    expect(countInitialMarkedExistsSql('ROWS', 'ID', 'marker')).toBe('EXISTS(SELECT 1 FROM (ROWS) marker WHERE marker.id=ID)');
    expect(initialPhysicalCountJournalSql('ROWS', 'TAIL')).toContain("SELECT source.company_id,c.journal_id id FROM (ROWS) source JOIN inventory_counts c ON c.id=source.id");
    expect(initialPhysicalCountJournalSql('ROWS', 'TAIL').endsWith('TAIL')).toBe(true);
    for (const sql of [countInitialMarkedExistsSql('ROWS', 'ID'), initialPhysicalCountJournalSql('ROWS', 'TAIL')]) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });

  test('each r14 literal is defined exactly once in the canonical owner', () => {
    const shared = src('read-tail-sql.ts');
    const contract = JSON.parse(src('read-tail-sql.json')) as Record<string, string[]>;
    const joinSeg = (segs: string[], ...vals: string[]) => segs.map((s, i) => s + (vals[i] ?? '')).join('');
    // fam8 W154: literals live in the JSON contract; TS exports delegate once.
    expect(joinSeg(contract.countInitialMarkedExistsSql, '${rows}', '${alias}', '${alias}', '${id}')).toBe('EXISTS(SELECT 1 FROM (${rows}) ${alias} WHERE ${alias}.id=${id})');
    expect(joinSeg(contract.initialPhysicalCountJournalSql, '${rows}', '${tail}')).toContain('SELECT source.company_id,c.journal_id id FROM (${rows}) source JOIN inventory_counts c ON c.id=source.id');
    expect(shared.split('export const countInitialMarkedExistsSql').length - 1).toBe(1);
    expect(shared.split('export const initialPhysicalCountJournalSql').length - 1).toBe(1);
    expect(shared).not.toContain('export const initialPhysicalCountFinanceImagesSql'); // retired with the FinanceImages exports
  });

  test('count marker EXISTS alias variants are composed, never inlined', () => {
    const text = src('count-record-purchases.ts');
    expect(text).not.toContain('EXISTS(SELECT 1 FROM (${initialPhysicalStockMarkedRows})');
    expect(text).not.toContain('EXISTS(SELECT 1 FROM (${manufacturingInitialPhysicalStockMarkedRows})');
    expect(text).not.toContain('EXISTS(SELECT 1 FROM (${serviceInitialPhysicalStockMarkedRows})');
    expect(text).not.toContain('EXISTS(SELECT 1 FROM (${posInitialPhysicalStockMarkedRows})');
    expect(text.match(/countInitialMarkedExistsSql/g) ?? []).toHaveLength(5); // import + 4 callers
  });

  test('initial-count journals and finance images keep their shared tails and rows', () => {
    const text = src('finance-record-sources.ts');
    expect(text.match(/initialPhysicalCountJournalSql/g) ?? []).toHaveLength(5); // import + 4 callers (r46 adds sales)
    expect(text.match(/initialPhysicalCountFinanceImagesSql/g) ?? []).toHaveLength(0); // retired with the FinanceImages exports
    expect(text.match(/initialPhysicalCountJournalSql\([^)]*initialPhysicalCountJournalTail/g) ?? []).toHaveLength(3); // fam7 JSON contract W1157: tail arg composed at the three posted variants
    expect(text).not.toContain('`SELECT source.company_id,c.journal_id id FROM (${manufacturingInitialPhysicalStockCountSourceRows})');
    expect(text).not.toContain('`SELECT source.company_id,source.journal_id id,source.image FROM (${posInitialPhysicalStockSourceImages})');
  });
});
