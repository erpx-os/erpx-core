import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest prod consumers by distinct deletable const count (2, 2, 2;
// tie broken by occurrences 4, 4, 4 then lines 17, 15, 13, bytes 1030 over
// native-replay-probe.ts 965 at 13 lines; lane505 files
// landed-cost-purchases, pms-package-obligations,
// document-posting-preview-facts excluded; kept-category-only consumers
// excluded: INVENTORY_RD_WORKFLOW_DOCUMENT_*, count guards plus
// countFileSourceGuardKind, INVENTORY_LOCK_COUNT_SOURCE_* plus
// INVENTORY_RD_COUNT_MARKED_EXISTS, transit kinds). Only the deletable
// consts in each selected consumer are literalized.
const LITERALIZED: [string, string[]][] = [
  ['native-service-count-source.ts', [
    'inventory_rd_service_initial_count_row',
    'inventory_rd_service_count_persisted',
  ]],
  ['manufacturing-package-obligations.ts', [
    'inventory_lock_manufacturing_package_obligations',
    'inventory_rd_manufacturing_package_obligations',
  ]],
  ['pos-core-facts.ts', [
    'inventory_rd_active_reservations_total',
    'inventory_rd_ledger_movement_after',
  ]],
];
const DELETED_CONSTS = LITERALIZED.flatMap(([, literals]) => literals.map((literal) => literal.toUpperCase()));

describe('lane508 inventory kind literalization pins', () => {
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

  test('the six bridge exports are deleted; final exports deleted in lane581', () => {
    const bridge = adapter('native-inventory-read.ts');
    for (const name of DELETED_CONSTS) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_RD_WORKFLOW_DOCUMENT_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_TRANSFER',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER',
    ]) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS',
      'INVENTORY_RD_COUNT_MARKED_EXISTS',
    ]) expect(bridge, name).not.toContain(name);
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
