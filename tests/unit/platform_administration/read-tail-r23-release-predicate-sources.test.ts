import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));
vi.mock('@erpx/platform-catalogue/release-artifact.json', () => ({
  default: { softwareVersion: `release-${'a'.repeat(64)}` },
}));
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
vi.mock('@erpx/identity-access-server/public/platform-owner-projection-sources', () => ({
  platformOwnerProjectionSources: async () => Object.freeze({
    assignments: 'SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments',
  }),
}));

import {
  acceptedReleasePredicate,
  releaseCurrencyPredicate,
} from '../../../modules/platform-administration/server/src/adapters/release-predicate';
import { legalProductionScope } from '@erpx/platform-catalogue/production-scope';
import { platformOwnerProjectionSources as financePlatformSources } from '../../../modules/finance/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as commercePlatformSources } from '../../../modules/commerce/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as posPlatformSources } from '../../../modules/pos/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as pmsPlatformSources } from '../../../modules/pms/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as peoplePayrollPlatformSources } from '../../../modules/people-payroll/server/src/public/platform-owner-projection-sources';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

// Byte oracle from the pre-r23 inline currency template (r10 baseline).
const preCurrencyPredicate = async (companyExpression: string) => `(SELECT NOT EXISTS(SELECT 1 FROM (${(await financePlatformSources()).finance_charts}) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (${(await commercePlatformSources()).commerce_settings}) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (${posPlatformSources.pos_settings}) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (${pmsPlatformSources.pms_properties}) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (${peoplePayrollPlatformSources.hr_pay_groups}) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT ${companyExpression}::text AS id) scope_company)`;

describe('Platform Administration release-predicate template contract family (r23)', () => {
  test('the Rust-owned JSON contract keeps the retired template bytes', () => {
    const contract = source('adapters/release-predicate-sources.json');
    expect(sha(contract)).toBe('543299dcaba06988e4c13c09e51fe93dd5fe432a526939b701589fd6047b2195');
    const parsed = JSON.parse(contract) as Record<string, string>;
    expect(Object.keys(parsed).sort()).toEqual(['acceptedPredicate', 'currencyPredicate', 'requiredGate']);
    expect(parsed.currencyPredicate).toHaveLength(231);
    expect(parsed.acceptedPredicate).toHaveLength(597);
    expect(parsed.requiredGate).toHaveLength(842);
    for (const token of ['{financeProbe}', '{commerceProbe}', '{posProbe}', '{pmsProbe}', '{peopleProbe}', '{companyExpression}']) {
      expect(parsed.currencyPredicate).toContain(token);
    }
    for (const token of ['{revisionTable}', '{setupProjection}', '{scopeLiteral}', '{softwareLiteral}', '{latestReleaseId}', '{branchCurrency}', '{requiredGate}']) {
      expect(parsed.acceptedPredicate).toContain(token);
    }
    expect(parsed.requiredGate).toContain('{assignmentsProjection}');
    expect(contract).not.toMatch(/INSERT INTO|DELETE FROM|LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/);
  });

  test('the currency predicate renders byte-identical through the contract', async () => {
    for (const expression of ['?', 'release.company_id']) {
      expect(await releaseCurrencyPredicate(expression)).toBe(await preCurrencyPredicate(expression));
    }
    // Owner-controlled fragments are inserted literally, never as patterns.
    expect(await releaseCurrencyPredicate('t.$&')).toContain('(SELECT t.$&::text AS id) scope_company)');
    expect(await releaseCurrencyPredicate('?')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the built accepted predicate is byte-identical to the Rust port oracle', async () => {
    // Hashes/lengths pinned in Rust `release_predicate.rs` (oracle generated
    // from the pre-r23 TS generator, artifact release-<64 a>).
    const prod = await acceptedReleasePredicate('f.company_id');
    expect(prod).toHaveLength(4245);
    expect(sha(prod)).toBe('c6483cbd7f813ef4fc1bf374c1b72e29576a329b7be31aeca1c2477b07bf90b7');
    expect(prod).toContain('JOIN company_release_revisions revision');
    expect(prod).toContain('scope_company)');

    const legal = await acceptedReleasePredicate('f.company_id', legalProductionScope.version);
    expect(legal).toHaveLength(2208);
    expect(sha(legal)).toBe('63629e29b3ec01913a2ee43bbd85aa50209c59e33df1df1103ddc64b059bcd7d');
    expect(legal).toContain('JOIN company_legal_release_revisions revision');
    expect(legal).toContain('LIMIT 1)\n    \n    AND NOT EXISTS');
    expect(legal).not.toContain('organization_nodes');
    expect(legal).not.toContain('scope_company');
  });

  test('the replaced TypeScript literals are deleted and bound to the native contract', () => {
    const predicate = source('adapters/release-predicate.ts');
    expect(predicate).not.toContain('SELECT ');
    expect(predicate).toContain('release-predicate-sources.json');
    expect(predicate).toContain('predicateTemplates.currencyPredicate');
    expect(predicate).toContain('predicateTemplates.acceptedPredicate');
    expect(predicate).toContain('predicateTemplates.requiredGate');
    expect(predicate).toContain("latestReleaseIdSql('release.company_id', 'release.scope_version')");
    expect(predicate).toContain("activeBranchCountSql('release.company_id', { qualifier: 'branch' })");
    expect(predicate).toContain('derivedSourceExistsSql(`VALUES ${criteria}`');

    const rust = source('adapters/release_predicate.rs');
    expect(rust).toContain('include_str!("release-predicate-sources.json")');
    expect(rust).toContain('RELEASE_PREDICATE_SOURCES_JSON');
    expect(source('public/release_predicate.rs')).toContain('RELEASE_PREDICATE_SOURCES_JSON');
  });

  test('the pg_catalog engineering fence lives in the Rust-owned JSON contract', () => {
    const engineering = source('adapters/engineering-verification.ts');
    expect(engineering).toContain('engineering-verification-sources.json');
    expect((engineering.match(/SELECT /g) ?? []).length).toBe(0);
    const fence = source('adapters/engineering-verification-sources.json');
    expect(fence).toContain('/*erpx-native-engineering-fence*/');
    expect(fence).toContain('pg_catalog.pg_database');
    expect((fence.match(/SELECT /g) ?? []).length).toBe(2);
  });

  test('retirement:ts-statements drops from the r22 6-token owner tail to 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(6);
  });
});
