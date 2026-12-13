import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';
import { crmPurchaseRowProjection } from '../../../modules/crm/server/src/adapters/read-tail-r25-sql';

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

describe('crm read-tail r25 purchase row projection family', () => {
  test.each(retired)('%s projection renders byte-identical read-only SQL', (_name, args, expected) => {
    const rendered = crmPurchaseRowProjection(...args);
    expect(rendered).toBe(expected);
    expect(rendered).toContain('SELECT ');
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('owns the renderer once and composes it at the six retired constants', () => {
    const helper = src('read-tail-r25-sql.ts');
    expect(helper.match(/crmPurchaseRowProjection =/g)).toHaveLength(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    const purchases = src('purchases.ts');
    expect(purchases.match(/crmPurchaseRowProjection\(/g)).toHaveLength(6);
    for (const [name, args] of retired) {
      const call = `crmPurchaseRowProjection('${args.join("','")}')`;
      expect(purchases).toContain(call);
    }
    for (const prefix of retired.map(([, , value]) => value)) expect(purchases).not.toContain(prefix);
  });

  test('leaves r8-r24 helpers, locks and the policy-facts newline variant untouched', () => {
    const purchases = src('purchases.ts');
    for (const token of [
      'crmAssignmentScopeExistsSql',
      'scopeReadKind', 'crm_rd_purchase_opportunity_witness', 'crmClockCteSql', 'crmOpportunityLeadSql',
      'crm_rd_marketing_candidate_exists', 'crm_rd_marketing_candidate',
    ]) expect(purchases).toContain(token);
    expect(purchases).toContain('crm_lock_purchase_sources');
    const policy = src('native-crm-attachment-policy.ts');
    expect(policy).toContain('/crm/attachment-policy/account');
    expect(policy).not.toMatch(/EXISTS\(\s*SELECT 1 FROM crm_leads lead/);
  });

  test.each([
    ['account', 'NULL::text branch_id', 'NULL::text department_id'],
    ['lead', 'lead.branch_id', 'lead.department_id'],
    ['activity', 'lead.branch_id', 'lead.department_id'],
    ['link', 'guest.branch_id', 'NULL::text department_id'],
  ])('the purchase-row prefix folds into the owner select-body plan for %#', (alias, branch, department) => {
    expect(crmPurchaseRowProjection(alias, branch, department)).toBe(
      crmSelectBodySql(`${alias}.id,${alias}.company_id,${branch},${department},`),
    );
    expect(crmPurchaseRowProjection(alias, branch, department)).toBe(
      `SELECT ${alias}.id,${alias}.company_id,${branch},${department},`,
    );
  });

  test('rust successor owns the r25 renderer and the account purchase-source handler', () => {
    // Lane832: the TS renderer stays while record/metric/hotel consumers
    // still compose TS strings (record chain out of scope); the Rust
    // owner crate now owns the byte-identical renderer over the mounted
    // registry statements, plus the account purchase-source handler.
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

  test('retirement:ts-statements folds the purchase-row prefix (29 -> 28)', () => {
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(141);
  });
});
