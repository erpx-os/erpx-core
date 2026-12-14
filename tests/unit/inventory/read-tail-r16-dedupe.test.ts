import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  terminalReceiptMatchSql,
} from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

const terminalOwners = ['finance-record-sources.ts'] as const;
const transitOwners = ['inventory-transit.ts'] as const;
// Package-obligation adapters retired the terminal-receipt composition to
// native read plans; they assert the native kind, never the TS helper.
const retiredTerminalKinds: [string, string][] = [
  ['sales-package-obligations.ts', 'inventory_rd_sales_package_obligations_sales'],
  ['supply-package-obligations.ts', 'inventory_rd_supply_package_obligations'],
  ['manufacturing-package-obligations.ts', 'inventory_rd_manufacturing_package_obligations'],
  ['pos-package-obligations.ts', 'inventory_rd_pos_package_facts'],
];

describe('Inventory read-tail r16 parameterized-EXISTS-family dedupe', () => {
  test('canonical helpers render the exact byte-identical SQL and stay read-only', () => {
    expect(terminalReceiptMatchSql('ROWS', 'count', 'c.id', 'c.company_id', 'c.status', 'c.version'))
      .toBe("EXISTS(SELECT 1 FROM (ROWS) terminal WHERE terminal.kind='count' AND terminal.id=c.id AND terminal.company_id=c.company_id AND terminal.status=c.status AND terminal.version=c.version)");
    expect(terminalReceiptMatchSql('ROWS', 'landed-cost', 'cost.id', 'cost.company_id', 'cost.status', 'cost.version'))
      .toBe("EXISTS(SELECT 1 FROM (ROWS) terminal WHERE terminal.kind='landed-cost' AND terminal.id=cost.id AND terminal.company_id=cost.company_id AND terminal.status=cost.status AND terminal.version=cost.version)");
    for (const sql of [
      terminalReceiptMatchSql('ROWS', 'count', 'c.id', 'c.company_id', 'c.status', 'c.version'),
    ]) readOnly(sql);
  });

  test('each r16 literal is defined exactly once in the canonical owner', () => {
    const shared = src('read-tail-sql.ts');
    const contract = JSON.parse(src('read-tail-sql.json')) as Record<string, string[]>;
    const joinSeg = (segs: string[], ...vals: string[]) => segs.map((s, i) => s + (vals[i] ?? '')).join('');
    // fam8 W154: literal lives in the JSON contract.
    expect(joinSeg(contract.terminalReceiptMatchSql, '${rows}', '${kind}', '${id}', '${company}', '${status}', '${version}')).toBe('EXISTS(SELECT 1 FROM (${rows}) terminal WHERE terminal.kind=\'${kind}\' AND terminal.id=${id} AND terminal.company_id=${company} AND terminal.status=${status} AND terminal.version=${version})');
    expect(shared).not.toContain('export const transitLossDecisionPendingSql'); // retired to INVENTORY_RD_TRANSIT_* plans
  });

  test('terminal-receipt match is composed, never inlined, in every named adapter', () => {
    const inline = (rows: string) => `EXISTS(SELECT 1 FROM (${rows}) terminal WHERE terminal.kind=`;
    for (const name of terminalOwners) {
      const text = src(name);
      expect(text, name).not.toContain(inline('${supplyInventoryTerminalReceipts}'));
    }
    expect(src('finance-record-sources.ts').match(/terminalReceiptMatchSql/g) ?? []).toHaveLength(2);
    for (const [file, kind] of retiredTerminalKinds) {
      expect(src(file).match(/terminalReceiptMatchSql\(/g) ?? [], file).toHaveLength(0);
      expect(src(file), file).toContain(kind);
    }
  });

  test('transit loss-decision guard is composed, never inlined, in every named adapter', () => {
    for (const name of transitOwners) {
      const text = src(name);
      expect(text, name).not.toMatch(/NOT EXISTS\(SELECT 1 FROM inventory_transit_events \w+ WHERE \w+\.proposal_id=/);
    }
    expect(src('inventory-transit.ts').match(/transitLossDecisionPendingSql/g) ?? []).toHaveLength(0);
    expect(src('inventory-transit.ts')).toContain("'inventory_rd_transit_scoped'");
    expect(src('supply-package-obligations.ts').match(/transitLossDecisionPendingSql\(/g) ?? []).toHaveLength(0);
    expect(src('supply-package-obligations.ts')).toContain('inventory_rd_supply_package_obligations');
  });

  test('retirement:ts-statements stays strictly below the r16 BEFORE=428 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(428);
  });
});
