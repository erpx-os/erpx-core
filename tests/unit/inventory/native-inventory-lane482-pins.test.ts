import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest pure deletable consumers by distinct const count (4, 4, 3;
// kept-category consumers excluded: workflow-document consts, count guards
// plus countFileSourceGuardKind, LOCK_COUNT_SOURCE_RECEIPTS; transit kinds
// kept because the legacy transit-writer oracle outside this lane's pin
// scope also consumes them).
const LITERALIZED: [string, string[]][] = [
  ['commerce-joined-facts.ts', [
    'inventory_rd_commerce_return_allocations_returned',
    'inventory_rd_commerce_return_allocations_order',
    'inventory_rd_commerce_return_allocations_line',
    'inventory_guard_commerce_order_line_available',
  ]],
  ['hospitality-addon-package-obligations.ts', [
    'inventory_lock_hospitality_stock',
    'inventory_rd_hospitality_addon_pos_restaurant',
    'inventory_rd_hospitality_addon_pos_hotel',
    'inventory_rd_hospitality_addon_pms_minibar',
  ]],
  ['inventory-landed-costs.ts', [
    'inventory_rd_landed_cost_detail_lines',
    'inventory_rd_landed_cost_detail_lots',
    'inventory_rd_landed_cost_detail_events',
  ]],
];
const DELETED_CONSTS = LITERALIZED.flatMap(([, literals]) => literals.map((literal) => literal.toUpperCase()));

describe('lane482 inventory kind literalization pins', () => {
  test('selected consumers carry literals, not bridge consts', () => {
    for (const [file, literals] of LITERALIZED) {
      const text = adapter(file);
      for (const literal of literals) {
        expect(text, file).toContain(`'${literal}'`);
        expect(text, file).not.toContain(literal.toUpperCase());
      }
      expect(text, file).toContain("from './native-inventory-read'");
    }
  });

  test('the eleven bridge exports are deleted; final exports deleted in lane581', () => {
    const bridge = adapter('native-inventory-read.ts');
    for (const name of DELETED_CONSTS) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_RD_WORKFLOW_DOCUMENT_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_TRANSFER',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER',
    ]) expect(bridge, name).not.toContain(name);
    expect(bridge, 'INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS').not.toContain('INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS');
  });

  test('no prod adapter namespace-imports or dynamically imports the bridge', () => {
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (!entry.endsWith('.ts')) continue;
      const text = adapter(entry);
      expect(text, entry).not.toMatch(/import\s+\*\s+as\s+\w+\s+from\s+['"][^'"]*native-inventory-read['"]/);
      expect(text, entry).not.toMatch(/import\(\s*['"][^'"]*native-inventory-read['"]\s*\)/);
    }
  });
});
