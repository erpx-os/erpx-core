import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const plans = () => JSON.parse(src('commercial-native-plans.json')) as {
  fragments: Record<string, string>;
};

describe('Commercial read-tail r12 purchase-scope shell retirement', () => {
  test('the purchase-scope TS renderer is deleted', () => {
    expect(() => src('commercial-read-tail-r12-sources.ts')).toThrow();
    const boundary = readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/public/purchase-boundary-client.ts'), 'utf8');
    expect(boundary).not.toContain('purchaseScopeRead');
    expect(boundary).toContain("nativeCommercialOwnerDynamic('purchase.assertion-eval'");
    expect(boundary).toContain("nativeCommercialOwnerDynamic('purchase.observation-eval'");
    expect(boundary).not.toContain('plans.fragments.purchaseAssertion');
    expect(boundary).not.toContain('plans.fragments.purchaseObservation');
  });

  test('the native fragments carry the CTE and capability binds', () => {
    const { fragments } = plans();
    for (const fragment of [fragments.purchaseAssertion, fragments.purchaseObservation]) {
      expect(fragment).toContain('WITH purchase_scope AS MATERIALIZED (SELECT ?::text company_id');
      expect(fragment).toContain('${predicate}');
      expect(fragment).toContain('FROM purchase_scope');
    }
    expect(fragments.purchaseObservation.match(/\?/g)).toHaveLength(3);
  });
});
