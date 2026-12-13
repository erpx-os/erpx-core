import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmLeadRowSourceSql } from '../../../modules/crm/server/src/adapters/read-tail-r40-sql';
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

/** Concrete stand-ins for the interpolations the retired call sites passed. */
const FIN = 'FIN_PARTIES';
const ACCT_FILTER = 'ACCT_NATIVE_FILTER';
const ACCT_SCOPE = 'ACCT_OR_CONTACT_SCOPE';
const PMS_PROP = 'PMS_PROPERTIES';
const GUEST_FILTER = 'GUEST_NATIVE_FILTER';
const CONTACT_SCOPE = 'CONTACT_SCOPE';
const PMS_REC = 'PMS_RECORDS';
const HR = 'HR_PEOPLE';
const CRM_WHERE = 'CRM_SCOPE_WHERE';
const ASSIGN = 'ASSIGNMENTS';
const ELIG = 'RECIPIENT_ELIGIBILITY';
const OPP_ROWS = 'OPP_ROWS';
const LEAD_ROWS = 'LEAD_ROWS';
const OPP_LEAD = 'OPP_LEAD_SQL';
const OPP_EXISTS = 'OPP_EXISTS_SQL';

/** The seven retired inline SQL literals, exactly as they read at HEAD with
 * each interpolation replaced by the fragment its call site supplied. The
 * guest-link read retains its two-space continuation indentation. */
const retired: Array<[string, string, string]> = [
  ['metric lead rows (metric-purchases)',
    crmLeadRowSourceSql(
      `FROM crm_leads lead JOIN (${OPP_ROWS}) actual ON actual.id=lead.id AND actual.company_id=lead.company_id`),
    `SELECT lead.* FROM crm_leads lead JOIN (${OPP_ROWS}) actual ON actual.id=lead.id AND actual.company_id=lead.company_id`],
  ['valid lead rows (record-purchases, NOT EXISTS / EXISTS tails)',
    crmLeadRowSourceSql(
      `FROM (${LEAD_ROWS}) lead WHERE NOT EXISTS(${OPP_LEAD}lead.id) OR EXISTS(${OPP_EXISTS}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`),
    `SELECT lead.* FROM (${LEAD_ROWS}) lead WHERE NOT EXISTS(${OPP_LEAD}lead.id) OR EXISTS(${OPP_EXISTS}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`],
];

describe('crm read-tail r40 byte-identical tail composition', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect(rendered).toContain('SELECT ');
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the three r40 heads route through the owner bare-SELECT renderer', () => {
    const helper = src('read-tail-r40-sql.ts');
    expect(helper).toContain("import { crmSelectBodySql } from './read-tail-r46-sql';");
    expect(helper.match(/crmSelectBodySql\(/g)).toHaveLength(1);
    expect(helper).not.toContain('crmScopedDescListSql');
    expect(helper).not.toContain('crmDistinctOwnerSql');
    const r46 = src('read-tail-r46-sql.ts');
    expect(r46.match(/crmSelectBodySql =/g)).toHaveLength(1);
    expect((r46.match(/SELECT /g) ?? []).length).toBe(1);
    expect(crmSelectBodySql('lead.* FROM crm_leads')).toBe('SELECT lead.* FROM crm_leads');
    expect(crmSelectBodySql('DISTINCT id FROM assignments')).toBe('SELECT DISTINCT id FROM assignments');
    expect(crmSelectBodySql('id FROM accounts ORDER BY id')).toBe('SELECT id FROM accounts ORDER BY id');
  });

  test('scoped list keeps multiline body indentation verbatim', () => {
    const body = `g.id,g.contact_id,g.guest_id
  FROM crm_guest_links g
  WHERE g.company_id=? AND ${GUEST_FILTER} AND ${CONTACT_SCOPE}`;
    expect(crmSelectBodySql(body + ' ORDER BY g.created_at DESC LIMIT 200'))
      .toBe(`SELECT g.id,g.contact_id,g.guest_id
  FROM crm_guest_links g
  WHERE g.company_id=? AND ${GUEST_FILTER} AND ${CONTACT_SCOPE} ORDER BY g.created_at DESC LIMIT 200`);
  });

  test('owns each renderer once and composes it at the seven retired sites', () => {
    const helper = src('read-tail-r40-sql.ts');
    for (const name of ['crmLeadRowSourceSql']) {
      expect(helper.match(new RegExp(`${name} =`, 'g'))).toHaveLength(1);
    }
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);

    const i = src('identities.ts');
    // The identity account and guest-link lists are native owner reads now.
    expect(i.match(/crmScopedDescListSql\(/g) ?? []).toHaveLength(0);
    expect(i).not.toContain('crmNativeReadFilter(');
    expect(i).not.toContain('accountOrContactLeadScopeSql(');
    expect(i).toContain('crm_rd_identity_accounts');
    expect(i).toContain('crm_rd_identity_guest_links');
    expect(i).not.toContain('`SELECT a.id,a.kind');
    expect(i).not.toContain('`SELECT g.id,g.contact_id');

    const l = src('leads.ts');
    expect(l.match(/crmScopedDescListSql\(/g) ?? []).toHaveLength(0);
    expect(l.match(/crmDistinctOwnerSql\(/g) ?? []).toHaveLength(0);
    expect(l).not.toContain('CRM_RD_LEAD_RECIPIENT_OWNERS');
    expect(l).not.toContain('CRM_RD_LEAD_GUEST_CANDIDATES');
    expect(l).not.toContain('CRM_RD_LEAD_SOURCE_FOLLOWUPS');
    expect(l).not.toContain('`SELECT DISTINCT c.owner_id');
    expect(l).not.toContain('`SELECT g.id,g.data_json');

    const a = src('analytics.ts');
    expect(a.match(/crmDistinctOwnerSql\(/g) ?? []).toHaveLength(0);
    expect(a).not.toContain("import {crmScopedDescListSql} from './read-tail-r40-sql';");
    expect(a).toContain('crm_rd_analytics_candidates_enforced');
    expect(a).toContain('crm_rd_analytics_owner_options');
    expect(a).not.toContain('`SELECT DISTINCT l.owner_id');

    const m = src('metric-purchases.ts');
    expect(m.match(/crmLeadRowSourceSql\(/g)).toHaveLength(1);
    expect(m).toContain("import {crmLeadRowSourceSql} from './read-tail-r40-sql';");
    expect(m).toContain("const rows=crmLeadRowSourceSql(`FROM crm_leads lead JOIN (${crmPurchaseOpportunityRows})");
    expect(m).not.toContain('`SELECT lead.* FROM crm_leads lead');

    const r = src('record-purchases.ts');
    expect(r.match(/crmLeadRowSourceSql\(/g)).toHaveLength(1);
    expect(r).toContain("import {crmLeadRowSourceSql} from './read-tail-r40-sql';");
    expect(r).toContain('WHERE NOT EXISTS(${crmOpportunityLeadSql}lead.id) OR EXISTS(${crmOpportunityExistsSql}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`)');
    expect(r).not.toContain('`SELECT lead.* FROM (${crmPurchaseLeadRows})');
  });

  test('keeps every caller bind order unchanged', () => {
    const i = src('identities.ts'), l = src('leads.ts'), a = src('analytics.ts');
    expect(i).toContain('filtered?\'crm_rd_identity_accounts_filtered\':\'crm_rd_identity_accounts\',[a.companyId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(i).toContain('filtered?\'crm_rd_identity_guest_links_filtered\':\'crm_rd_identity_guest_links\',[a.companyId,a.branchId,a.branchId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(l).not.toContain('nativeCrmReadAll<{id:string;name:string}>(CRM_RD_LEAD_RECIPIENT_OWNERS,[a.companyId,a.companyId,id],write)');
    expect(l).not.toContain('nativeCrmReadAll<Row>(CRM_RD_LEAD_GUEST_CANDIDATES,[a.companyId,a.branchId,a.branchId],write)');
    expect(l).not.toContain('nativeCrmReadAll<Row>(CRM_RD_LEAD_SOURCE_FOLLOWUPS,[a.companyId,row.account_customer_id,a.branchId,a.branchId,a.departmentId,a.departmentId],write)');
    expect(a).toContain('\'crm_rd_analytics_owner_options_scoped\',[a.companyId,a.branchId,a.branchId,...crm.args],write)');
  });

  test('leaves locks, command receipts, native kinds and r8-r39 helpers untouched', () => {
    expect(src('purchases.ts')).toContain('crm_lock_purchase_sources');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).toContain(kind);
    for (const [file, token] of [
      ['read-tail-r25-sql.ts', 'export const crmPurchaseRowProjection'],
      ['read-tail-r33-sql.ts', 'export const crmClockedSourceScopeSql'],
      ['read-tail-r37-sql.ts', 'export const crmSalesOpportunitySql'],
    ] as const) expect(src(file)).toContain(token);
  });

  test('retirement:ts-statements drops from the r39 AFTER=99 to 91 after r41 reuse', () => {
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(95);
  });
});
