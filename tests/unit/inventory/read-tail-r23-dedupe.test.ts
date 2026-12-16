import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

const ownership = [
  "EXISTS(SELECT 1 FROM inventory_count_lines l WHERE l.id=child.count_line_id AND l.count_id=d.id)",
  "EXISTS(SELECT 1 FROM inventory_landed_cost_lines l WHERE l.id=child.landed_cost_line_id AND l.landed_cost_id=d.id)",
  "EXISTS(SELECT 1 FROM inventory_transit_lines l WHERE l.id=child.transit_line_id AND l.transit_id=d.id)",
  "EXISTS(SELECT 1 FROM inventory_transit_events e WHERE e.id=child.event_id AND e.transit_id=d.id)",
  "EXISTS(SELECT 1 FROM inventory_transfer_lines l WHERE l.id=child.transfer_line_id AND l.transfer_id=d.id)",
];

describe('Inventory read-tail r23 child-line ownership guards', () => {
  test('the attachment image SQL moved to the native registry byte-identically', () => {
    const text = src('attachment-read-sources.ts');
    expect(text).not.toContain('childLineOwnerExistsSql(');
    for (const guard of ownership) expect(text).not.toContain(guard);
    const rust = src('native_command_sql.rs');
    for (const guard of ownership) expect(rust).toContain(guard);
  });

  test('the retired TS helper is gone and the attachment bridge selects fixed kinds', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('childLineOwnerExistsSql');
    const text = src('attachment-read-sources.ts');
    for (const kind of [
      'inventory_rd_attachment_image_stock_count',
      'inventory_rd_attachment_image_landed_cost',
      'inventory_rd_attachment_image_lot',
      'inventory_rd_attachment_image_transit',
      'inventory_rd_attachment_image_transfer',
    ]) expect(text).toContain(kind);
  });

  test('retirement:ts-statements stays strictly below the r23 BEFORE=380 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(380);
  });
});
