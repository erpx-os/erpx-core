import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  crmPurchaseAccountRows,
  crmPurchaseActivityRows,
  crmPurchaseContactRows,
  crmPurchaseGuestLinkRows,
  crmPurchaseLeadRows,
  crmPurchaseOpportunityRows,
} from '../../../modules/crm/server/src/adapters/purchases';
import { crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(owner, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

/** Retired inline prefixes, exactly as they read before r25. */
const retired: Array<[string, [string, string, string], string]> = [
  ['account', ['account', 'NULL::text branch_id', 'NULL::text department_id'], 'SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,'],
  ['contact', ['contact', 'NULL::text branch_id', 'NULL::text department_id'], 'SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,'],
  ['lead', ['lead', 'lead.branch_id', 'lead.department_id'], 'SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,'],
  ['activity', ['activity', 'lead.branch_id', 'lead.department_id'], 'SELECT activity.id,activity.company_id,lead.branch_id,lead.department_id,'],
  ['opportunity', ['lead', 'lead.branch_id', 'lead.department_id'], 'SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,'],
  ['guest-link', ['link', 'guest.branch_id', 'NULL::text department_id'], 'SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,'],
];

/** SHA-256 of each composed purchase-row constant as rendered before the
 *  fam11 fold (captured at base cf56f52b). The fold must not change a byte. */
const beforeHashes: Record<string, string> = {
  account: 'fea1091d17ab69023dd0a4c41c94294be73bcd7f86200f1cf08a9fff9b684291',
  contact: '2d61500ad82a9ddbf94411985107ab97fe051212e55db2e1458572b2da5ef4e7',
  lead: 'c492e06f2df8513aa1d33b36760f7559e594fdb7adc21aea3bb4db5a5465b6ea',
  activity: '6f8ae2d26cfaa0aaaaf4096907b563d02b6cc4493ac1f847ace0bfa3f972c816',
  opportunity: '4334ba27d4a3811bca7e0f389304fec8af3715595067b88bb4bc22cf95404fa6',
  guestLink: 'efd76d22982a2154c674e830421f555d9ad5aeab970d4493ee0d32addb5b8c9a',
};

const renderedRows: Record<string, string> = {
  account: crmPurchaseAccountRows,
  contact: crmPurchaseContactRows,
  lead: crmPurchaseLeadRows,
  activity: crmPurchaseActivityRows,
  opportunity: crmPurchaseOpportunityRows,
  guestLink: crmPurchaseGuestLinkRows,
};

/** Family-11 (retire.crm.next-read-family-11): the r25 wrapper
 *  `crmPurchaseRowProjection(alias, branch, department)` existed only to
 *  render `SELECT ${alias}.id,${alias}.company_id,${branch},${department},`
 *  via r46. Its sole production callers were the six purchase-row constants
 *  in purchases.ts, so each site now calls the canonical r46 select-body
 *  renderer directly with the same body text. The r30 current-scope part of
 *  the original handoff already retired before this base (see
 *  read-tail-r30-dedupe.test.ts); rendered bytes are unchanged, pinned by
 *  the prefix table and the before-hash table above. Executable purchase
 *  source reads were already native (`crm_rd_purchase_source_*` kinds via
 *  `nativeCrmReadFirst` in purchases.ts `source()`); the Rust owner crate
 *  (purchase_row_projection.rs) owns the byte-identical renderer over the
 *  mounted registry statements. The composed TS row strings remain only as
 *  scope fragments for record-purchases / metric-purchases consumers. */
describe('crm read-tail r25 purchase row projection folded into canonical select-body renderer', () => {
  test.each(retired)('%s constant keeps the byte-identical read-only projection prefix', (name, _args, expected) => {
    const key = name === 'guest-link' ? 'guestLink' : name;
    const rendered = renderedRows[key]!;
    expect(rendered.startsWith(expected)).toBe(true);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the six composed constants are byte-identical to the pre-fold render', () => {
    for (const [key, rendered] of Object.entries(renderedRows)) {
      expect(createHash('sha256').update(rendered).digest('hex'), key).toBe(beforeHashes[key]);
    }
  });

  test('each prefix still folds into the owner select-body plan', () => {
    for (const [, [alias, branch, department], expected] of retired) {
      expect(crmSelectBodySql(`${alias}.id,${alias}.company_id,${branch},${department},`)).toBe(expected);
    }
    expect(crmPurchaseAccountRows.startsWith(crmSelectBodySql('account.id,account.company_id,NULL::text branch_id,NULL::text department_id,'))).toBe(true);
    expect(crmPurchaseGuestLinkRows.startsWith(crmSelectBodySql('link.id,link.company_id,guest.branch_id,NULL::text department_id,'))).toBe(true);
  });

  test('retires the r25 wrapper module with zero production callers', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r25-sql.ts'))).toBe(false);
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmPurchaseRowProjection(');
    expect(purchases).not.toContain('read-tail-r25-sql');
    for (const [, [alias, branch, department]] of retired) {
      expect(purchases).toContain(`crmSelectBodySql('${alias}.id,${alias}.company_id,${branch},${department},')`);
    }
    // No remaining TS production caller imports the retired wrapper.
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain("from './read-tail-r25-sql'");
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain('from "./read-tail-r25-sql"');
    }
  });

  test('leaves r30, locks, native kinds and sibling helpers untouched', () => {
    const purchases = src('purchases.ts');
    for (const token of [
      'crmAssignmentScopeExistsSql',
      'scopeReadKind', 'crm_rd_purchase_opportunity_witness', 'crmClockCteSql', 'crmOpportunityLeadSql',
      'crm_rd_marketing_candidate_exists', 'crm_rd_marketing_candidate',
      'crm_rd_purchase_source_lead', 'crm_rd_purchase_source_guest_link',
    ]) expect(purchases).toContain(token);
    expect(purchases).toContain('crm_lock_purchase_sources');
    expect(src('native_read_access_sql.rs')).toContain('?::text company_id');
    const policy = src('native-crm-attachment-policy.ts');
    expect(policy).toContain('/crm/attachment-policy/account');
    expect(policy).not.toMatch(/EXISTS\(\s*SELECT 1 FROM crm_leads lead/);
    expect(src('record-purchases.ts')).toContain('crmPurchaseLeadRows');
    expect(src('metric-purchases.ts')).not.toContain('crmPurchaseOpportunityRows');
  });

  test('rust successor owns the r25 renderer and the account purchase-source handler', () => {
    const rust = src('purchase_row_projection.rs');
    expect(rust).toContain('pub fn crm_purchase_row_projection');
    expect(rust).toContain('pub fn select_body_sql');
    expect(rust).toContain('pub async fn read_purchase_source_account');
    expect(rust).toContain('CRM_RD_PURCHASE_SOURCE_ACCOUNT');
    for (const [, args, expected] of retired) {
      expect(rust).toContain(`"${expected.slice(0, 40)}`);
      void args;
    }
    expect(src('../public/purchase_row_projection.rs')).toContain('crm_purchase_row_projection');
    const registry = src('native_read_workspace_sql.rs');
    for (const kind of ['crm_rd_purchase_source_account', 'crm_rd_purchase_source_contact', 'crm_rd_purchase_source_lead', 'crm_rd_purchase_source_activity', 'crm_rd_purchase_source_guest_link']) {
      expect(registry).toContain(kind);
    }
  });

  test('retirement:ts-statements holds at the canonical renderers (1 SELECT token)', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(141);
  });
});
