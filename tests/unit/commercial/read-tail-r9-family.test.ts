import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const rust = () => src('../public/native_read.rs');

describe('Commercial read-tail r9 projection snapshot retirement', () => {
  test('the projection header lock and history read are native kinds', () => {
    expect(() => src('commercial-read-tail-r9-sources.ts')).toThrow();
    const projection = src('projection.ts');
    expect(projection).toContain("nativeCommercialOwnerRead('projection.snapshot-header-lock')");
    expect(projection).toContain("nativeCommercialOwnerRead('projection.history-months')");
    expect(projection).not.toContain('holdingSnapshotReadSql');
    expect(projection).not.toContain(' FOR UPDATE');
  });

  test('the header lock stays caller-owned inside the native plan bytes', () => {
    const owner = rust();
    expect(owner).toContain('"SELECT refreshed_at FROM billing_usage_snapshots WHERE holding_id=? AND month=? FOR UPDATE"');
    expect(owner).toContain('"SELECT month FROM billing_usage_snapshots WHERE holding_id=?"');
  });
});
