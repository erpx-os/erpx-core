import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const domain = () => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/owner_read.rs'), 'utf8');

describe('Commercial read-tail r4 purchase-fact and coverage retirement', () => {
  test('the purchase-fact and singleton renderers are deleted', () => {
    expect(() => src('commercial-read-tail-r4-sources.ts')).toThrow();
    expect(() => src('commercial-read-tail-r26-sources.ts')).toThrow();
    const grants = src('package-grants.ts');
    expect(grants).toContain("nativeCommercialOwnerRead('purchase.facts')");
    expect(grants).not.toContain('purchaseFactAgg');
    expect(grants).not.toContain('jsonb_agg(to_jsonb(g)');
  });

  test('the native owner registry owns both retired reads', () => {
    const owner = domain();
    expect(owner).toContain('pub const PURCHASE_FACTS: &str = "purchase.facts";');
    expect(owner).toContain('pub const PRINCIPAL_COVERAGE: &str = "projection.principal-coverage";');
    const projection = src('projection.ts');
    expect(projection).toContain("nativeCommercialOwnerRead('projection.principal-coverage')");
    expect(projection).not.toContain('coverageProbe');
    const rust = src('../public/native_read.rs');
    expect(rust).toContain('"SELECT since_at FROM billing_principal_status_coverage WHERE singleton=TRUE"');
    expect(rust).toContain('"SELECT started_at FROM billing_seat_history_coverage WHERE singleton=1"');
  });
});
