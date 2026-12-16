import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const domain = () => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/owner_read.rs'), 'utf8');

describe('Commercial read-tail r25 purchase-fact aggregate retirement', () => {
  test('the TS aggregate helpers are gone and callers use native kinds', () => {
    expect(() => src('commercial-read-tail-r4-sources.ts')).toThrow();
    expect(src('package-grants.ts')).toContain("nativeCommercialOwnerRead('purchase.facts')");
    expect(src('package-grants.ts')).not.toContain('purchaseFactAgg');
    expect(src('projection.ts')).toContain("nativeCommercialOwnerRead('projection.principal-coverage')");
    expect(src('projection.ts')).not.toContain('coverageProbe');
  });

  test('the exact aggregate stays in the native owner registry', () => {
    const owner = domain();
    expect(owner).toContain('pub const SQL_PURCHASE_FACTS');
    expect(owner).toContain('jsonb_agg(to_jsonb(g) ORDER BY package_id)');
    expect(owner).toContain('jsonb_agg(to_jsonb(h) ORDER BY package_id,package_version)');
  });
});
