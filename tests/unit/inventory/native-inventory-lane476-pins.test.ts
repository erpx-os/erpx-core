import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest pure deletable consumers by distinct const count (kept-category
// consumers excluded: workflow-document, count guards, count-source receipts;
// transit kept because its SCOPED/LIST consts are also consumed by the legacy
// transit writer oracle outside this lane's pin scope), plus the service
// initial-entry sibling left by lane473 (sole prod consumer of its two consts).
const LITERALIZED: [string, string[]][] = [
  ['records-record-details-owned-facts.ts', [
    'inventory_rd_ledger_supplement_rows',
    'inventory_rd_lot_balance_supplement_rows',
    'inventory_rd_ledger_supplement_row',
    'inventory_rd_lot_supplement_row',
    'inventory_rd_stock_supplement_row',
  ]],
  ['inventory-transfers.ts', [
    'inventory_rd_transfer_option_lots',
    'inventory_rd_transfer_detail_lines',
    'inventory_rd_transfer_detail_allocations',
    'inventory_rd_transfer_detail_decisions',
  ]],
  ['attachment-read.ts', [
    'inventory_rd_attachment_current_plain',
    'inventory_rd_attachment_current_authority',
    'inventory_rd_attachment_current_hr',
    'inventory_rd_attachment_current_authority_hr',
  ]],
  ['service-initial-physical-stock-count.ts', [
    'inventory_rd_initial_entry_service_history',
    'inventory_rd_initial_entry_service_new',
  ]],
];
const DELETED_CONSTS = LITERALIZED.flatMap(([, literals]) => literals.map((literal) => literal.toUpperCase()));

describe('lane476 inventory kind literalization pins', () => {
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

  test('the fifteen bridge exports are deleted; final exports deleted in lane581', () => {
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
