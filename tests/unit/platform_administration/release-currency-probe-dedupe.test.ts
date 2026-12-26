import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));
vi.mock('@erpx/finance-server/public/platform-owner-projection-sources', () => ({
  platformOwnerProjectionSources: async () => Object.freeze({
    finance_charts: 'SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts',
  }),
}));
vi.mock('@erpx/commerce-server/public/platform-owner-projection-sources', () => ({
  platformOwnerProjectionSources: async () => Object.freeze({
    commerce_settings: 'SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings',
  }),
}));

import { releaseCurrencyPredicate } from '../../../modules/platform-administration/server/src/adapters/release-predicate';
import { platformOwnerProjectionSources as financePlatformSources } from '../../../modules/finance/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as commercePlatformSources } from '../../../modules/commerce/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as posPlatformSources } from '../../../modules/pos/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as pmsPlatformSources } from '../../../modules/pms/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as people_payrollPlatformSources } from '../../../modules/people-payroll/server/src/public/platform-owner-projection-sources';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');

// Pre-dedupe literal copied verbatim from HEAD (r10 baseline, BEFORE=42). Used
// only as a byte-identity oracle; the five inline probes are no longer present.
const preCurrencyPredicate = async (companyExpression: string) => `(SELECT NOT EXISTS(SELECT 1 FROM (${(await financePlatformSources()).finance_charts}) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (${(await commercePlatformSources()).commerce_settings}) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (${posPlatformSources.pos_settings}) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (${pmsPlatformSources.pms_properties}) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (${people_payrollPlatformSources.hr_pay_groups}) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT ${companyExpression}::text AS id) scope_company)`;

describe('Platform Administration release-currency parameterized-family dedupe (r10)', () => {
  test('the shared probe is owner-local and byte-identical through the currency predicate', async () => {
    const text = source('adapters/release-predicate.ts');
    expect(text).toContain("return projectionSourceHeadSql('1', source, 'c', `c.company_id=scope_company.id AND ${condition}`)");
    expect(text).toContain('function thbCurrencyProbeSql');
    expect(text).not.toContain('export function thbCurrencyProbeSql');
    expect(await releaseCurrencyPredicate('?')).toContain("SELECT 1 FROM (SELECT");
    expect(await releaseCurrencyPredicate('?')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('releaseCurrencyPredicate renders byte-identical to the pre-dedupe literal', async () => {
    for (const expression of ['?', 'release.company_id']) {
      expect(await releaseCurrencyPredicate(expression)).toBe(await preCurrencyPredicate(expression));
    }
  });

  test('the probe body survives once in the helper and every family caller is composed', () => {
    const text = source('adapters/release-predicate.ts');
    expect(text.match(/function thbCurrencyProbeSql/g)).toHaveLength(1);
    expect(text.match(/export function thbCurrencyProbeSql/g)).toBeNull();
    expect(text.split('c.company_id=scope_company.id').length - 1).toBe(1);
    for (const call of [
      'thbCurrencyProbeSql(finance.finance_charts,',
      'thbCurrencyProbeSql(commerce.commerce_settings,',
      'thbCurrencyProbeSql(posPlatformSources.pos_settings,',
      'thbCurrencyProbeSql(pmsPlatformSources.pms_properties,',
      'thbCurrencyProbeSql(people_payrollPlatformSources.hr_pay_groups,',
    ]) expect(text).toContain(call);
    for (const inline of [
      'NOT EXISTS(SELECT 1 FROM (${finance.finance_charts})',
      'NOT EXISTS(SELECT 1 FROM (${commerce.commerce_settings})',
      'NOT EXISTS(SELECT 1 FROM (${people_payrollPlatformSources.hr_pay_groups})',
    ]) expect(text).not.toContain(inline);
  });
});

describe('Platform Administration r10 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r10 BEFORE=42 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(42);
  });
});
