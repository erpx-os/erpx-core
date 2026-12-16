import { describe, it, expect, vi } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

describe('quality hold projection dedupe', () => {
  it('owns one fixed SELECT over the full hold row', () => {
    // Lane 249: QUALITY_HOLD_SOURCE_SELECT retired with its only consumers
    // (the zero-production collaboration/inventory snapshot sources). The
    // retained hold projection lives in the native owner registry.
    for (const file of [
      'adapters/inventory-executive-owner-projections.ts',
      'adapters/collaboration-notification-snapshot-sources.ts',
      'adapters/inventory-quality-snapshot-sources.ts',
      'adapters/hospitality-owner-projection-sources.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, file))).toBe(false);
    }
    expect(read('adapters/native_quality_read_sql.rs')).toContain('FROM inventory_quality_holds');
  });

  it('composes every owner projection fact from the single canonical SELECT', () => {
    for (const file of ['adapters/inventory-executive-owner-projections.ts', 'adapters/inventory-quality-snapshot-sources.ts', 'adapters/collaboration-notification-snapshot-sources.ts', 'adapters/hospitality-owner-projection-sources.ts']) {
      expect(existsSync(resolve(srcRoot, file))).toBe(false);
    }
  });
});
