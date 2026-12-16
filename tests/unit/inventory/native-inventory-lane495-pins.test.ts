import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest prod consumers by distinct const count (4, 4, 3; lane492
// files excluded; kept-category-only consumers excluded: workflow-document
// consts, count guards plus countFileSourceGuardKind, transit kinds in
// inventory-transit/calendar-transit). Only the deletable consts in each
// mixed consumer are literalized; kept consts stay imported.
const LITERALIZED: [string, string[]][] = [
  ['initial-physical-stock-count-source.ts', [
    'inventory_rd_initial_count_source_proof',
  ]],
  ['service-initial-physical-stock-count-source.ts', [
    'inventory_rd_service_count_source_proof',
  ]],
  ['transfer-purchases.ts', [
    'inventory_rd_transfer_purchase_source',
    'inventory_rd_transfer_scope_allowed',
  ]],
];
const KEPT_IN_CONSUMER: [string, string[]][] = [
  ['initial-physical-stock-count-source.ts', [
    'inventory_lock_count_source_inventory',
  ]],
  ['service-initial-physical-stock-count-source.ts', [
    'inventory_lock_count_source_inventory_ledger',
  ]],
  ['transfer-purchases.ts', [
    'inventory_rd_transit_purchase_source',
  ]],
];
const DELETED_CONSTS = LITERALIZED.flatMap(([, literals]) => literals.map((literal) => literal.toUpperCase()));

describe('lane495 inventory kind literalization pins', () => {
  test('selected consumers carry literals, not bridge consts; lane581 consts literalized', () => {
    for (const [file, literals] of LITERALIZED) {
      const text = adapter(file);
      for (const literal of literals) {
        expect(text, file).toContain(`'${literal}'`);
        expect(text, file).not.toContain(literal.toUpperCase());
      }
      expect(text, file).toContain("from './native-inventory-read'");
    }
    for (const [file, kept] of KEPT_IN_CONSUMER) {
      const text = adapter(file);
      for (const name of kept) expect(text, file).toContain(name);
    }
  });

  test('the four bridge exports are deleted; final exports deleted in lane581', () => {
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
