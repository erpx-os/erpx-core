import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const plans = () => JSON.parse(src('commercial-native-plans.json')) as {
  fragments: Record<string, string>;
};

describe('Commercial read-tail r6 observation shell retirement', () => {
  test('the observation and snapshot builders are deleted', () => {
    expect(() => src('commercial-read-tail-r6-sources.ts')).toThrow();
    expect(() => src('commercial-read-tail-r13-sources.ts')).toThrow();
    const boundary = readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/public/purchase-boundary-client.ts'), 'utf8');
    expect(boundary).not.toContain('purchaseObservationAgg');
    expect(boundary).not.toContain('purchaseScopeRead');
    expect(boundary).toContain("nativeCommercialOwnerDynamic('purchase.observation-eval'");
    expect(boundary).not.toContain('plans.fragments.purchaseObservation');
  });

  test('the owner JSON contract owns the exact observation shell', () => {
    const observation = plans().fragments.purchaseObservation;
    expect(observation).toContain('SELECT true commercial_purchase_observation');
    expect(observation).toContain('${predicate} allowed');
    expect(observation).toContain('company_package_grants g');
    expect(observation).toContain('company_package_history_rights h');
    expect(observation).toMatch(/FROM purchase_scope$/);
    expect(observation).not.toMatch(/LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  });
});
