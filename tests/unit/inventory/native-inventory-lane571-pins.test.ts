import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Final cutover: each deleted bridge export had exactly one prod TS consumer
// (Rust registry names are a separate namespace). Multi-consumer exports
// INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS (4 prod files) and
// INVENTORY_RD_COUNT_MARKED_EXISTS (initial + service) were literalized in
// every prod consumer and deleted in lane581.
const LITERALIZED: [string, string[]][] = [
  ['inventory-transit.ts', [
    'inventory_rd_transit_scoped',
    'inventory_rd_transit_list',
    'inventory_rd_transit_lines',
    'inventory_rd_transit_events_with_resolution',
    'inventory_rd_transit_detail_lots',
  ]],
  ['transfer-purchases.ts', [
    'inventory_rd_transit_purchase_source',
  ]],
  ['calendar-transit-facts.ts', [
    'inventory_rd_calendar_transit_plain',
    'inventory_rd_calendar_transit_enforced',
  ]],
  ['count-attachment-purchases.ts', [
    'inventory_guard_count_file_initial_source_dev',
    'inventory_guard_count_file_initial_source_prod',
    'inventory_guard_count_file_service_source_dev',
    'inventory_guard_count_file_service_source_prod',
    'inventory_guard_count_file_pos_source_dev',
    'inventory_guard_count_file_pos_source_prod',
    'inventory_guard_count_file_manufacturing_source_dev',
    'inventory_guard_count_file_manufacturing_source_prod',
    'inventory_guard_count_file_quality_source',
    'inventory_guard_count_file_owner',
    'inventory_guard_count_authority',
  ]],
  ['initial-physical-stock-count-source.ts', [
    'inventory_lock_count_source_inventory',
  ]],
  ['service-initial-physical-stock-count-source.ts', [
    'inventory_lock_count_source_inventory_ledger',
  ]],
];
const DELETED_CONSTS = [
  'INVENTORY_RD_TRANSIT_SCOPED',
  'INVENTORY_RD_TRANSIT_LIST',
  'INVENTORY_RD_TRANSIT_LINES',
  'INVENTORY_RD_TRANSIT_EVENTS_WITH_RESOLUTION',
  'INVENTORY_RD_TRANSIT_DETAIL_LOTS',
  'INVENTORY_RD_TRANSIT_PURCHASE_SOURCE',
  'INVENTORY_RD_CALENDAR_TRANSIT_PLAIN',
  'INVENTORY_RD_CALENDAR_TRANSIT_ENFORCED',
  'INVENTORY_GUARD_COUNT_FILE_QUALITY_SOURCE',
  'INVENTORY_GUARD_COUNT_FILE_OWNER',
  'INVENTORY_GUARD_COUNT_AUTHORITY',
  'INVENTORY_GUARD_COUNT_FILE_INITIAL_SOURCE_DEV',
  'INVENTORY_GUARD_COUNT_FILE_INITIAL_SOURCE_PROD',
  'INVENTORY_GUARD_COUNT_FILE_SERVICE_SOURCE_DEV',
  'INVENTORY_GUARD_COUNT_FILE_SERVICE_SOURCE_PROD',
  'INVENTORY_GUARD_COUNT_FILE_POS_SOURCE_DEV',
  'INVENTORY_GUARD_COUNT_FILE_POS_SOURCE_PROD',
  'INVENTORY_GUARD_COUNT_FILE_MANUFACTURING_SOURCE_DEV',
  'INVENTORY_GUARD_COUNT_FILE_MANUFACTURING_SOURCE_PROD',
  'INVENTORY_LOCK_COUNT_SOURCE_INVENTORY',
  'INVENTORY_LOCK_COUNT_SOURCE_INVENTORY_LEDGER',
  'function countFileSourceGuardKind',
  'COUNT_FILE_SOURCE_GUARDS',
];

describe('lane571 inventory kind literalization pins', () => {
  test('sole prod consumers carry literals, not bridge consts', () => {
    for (const [file, literals] of LITERALIZED) {
      const text = adapter(file);
      for (const literal of literals) {
        expect(text, file).toContain(`'${literal}'`);
        expect(text, file).not.toContain(literal.toUpperCase());
      }
      expect(text, file).toContain("from './native-inventory-read'");
    }
    const countAttachment = adapter('count-attachment-purchases.ts');
    expect(countAttachment.match(/process\.env\.NODE_ENV === 'production'/g) ?? []).toHaveLength(4);
    expect(countAttachment).not.toContain('countFileSourceGuardKind');
  });

  test('deleted bridge exports are absent; final exports deleted in lane581', () => {
    const bridge = adapter('native-inventory-read.ts');
    for (const name of DELETED_CONSTS) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS',
      'INVENTORY_RD_COUNT_MARKED_EXISTS',
    ]) expect(bridge, name).not.toContain(name);
  });

  test('workflow-document dispatch barrel is untouched', () => {
    const dispatch = adapter('workflow-document-sources.ts');
    expect(dispatch).toContain('export function workflowDocument(');
    expect(dispatch).toContain('export function workflowDocumentPage(');
    expect(dispatch).toContain("'inventory_rd_workflow_document_stock_count'");
    expect(dispatch).toContain("'inventory_rd_workflow_document_page_transfer'");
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
