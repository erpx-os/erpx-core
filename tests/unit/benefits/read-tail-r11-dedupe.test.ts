import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const adapterDir = resolve(__dirname, '../../../modules/benefits/server/src/adapters');
const src = readFileSync(resolve(adapterDir, 'package-obligations.ts'), 'utf8');
const registry = readFileSync(resolve(adapterDir, 'native_owner_read_sql.rs'), 'utf8');

// benefitPackageSettlementSources retired (lane 208): the closed actual-source
// lineage is owned by the native 'benefits_rd_package_obligation_facts' registry, whose
// terminal_proven arms carry the same EXISTS predicates per kind.
describe('Benefits read-tail r11 parameterized settlement-source family', () => {
  test.each([
    ['plans', 'benefit_plan_events', 'p', 'plan', 'benefit_plans'],
    ['windows', 'benefit_window_events', 'w', 'window', 'benefit_enrollment_windows'],
    ['dependents', 'benefit_dependent_events', 'd', 'dependent', 'benefit_dependents'],
    ['elections', 'benefit_election_events', 'e', 'election', 'benefit_elections'],
  ] as const)('%s terminal predicate is owned by the native registry, not TypeScript', (_key, events, alias, kind, table) => {
    expect(src).not.toContain('benefitPackageSettlementSources');
    expect(src).not.toContain('settlementSource');
    expect(src).not.toContain('terminal_proven');
    expect(src).not.toContain('benefitExistsHead');
    expect(registry).toContain(`EXISTS(SELECT 1 FROM ${events} event JOIN command_receipts command ON command.record_id=${alias}.id`);
    expect(registry).toContain(`command.operation='benefits.${kind}.'||CASE WHEN event.action IN ('create','elect') THEN 'create' ELSE event.action END`);
    expect(registry).toContain(`WHERE event.${kind === 'window' ? 'window' : kind}_id=${alias}.id AND event.status=${alias}.status AND event.version<=${alias}.version) terminal_proven FROM ${table} ${alias}`);
  });

  test('the payroll-input arm is owned by the native registry and no TS family remains', () => {
    expect(registry).toContain("UNION ALL SELECT 'payroll-input'");
    expect(registry).toContain('FROM benefit_payroll_inputs h CROSS JOIN scope');
    expect(src).not.toContain('SELECT * FROM benefit_payroll_inputs');
    expect(src.match(/const settlementSource=/g) ?? []).toHaveLength(0);
    expect(src.match(/settlementSource\('benefit_/g) ?? []).toHaveLength(0);
    expect(src).not.toContain('export const benefitPackageSettlementSources');
  });

  test('the family adds no write or lock statement', () => {
    expect(src).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});
