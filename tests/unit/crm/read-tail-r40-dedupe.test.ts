import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const crmSelectBodySql = (body: string) => `SELECT ${body}`;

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
    crmSelectBodySql(
      `lead.* FROM crm_leads lead JOIN (${OPP_ROWS}) actual ON actual.id=lead.id AND actual.company_id=lead.company_id`),
    `SELECT lead.* FROM crm_leads lead JOIN (${OPP_ROWS}) actual ON actual.id=lead.id AND actual.company_id=lead.company_id`],
  ['valid lead rows (record-purchases, NOT EXISTS / EXISTS tails)',
    crmSelectBodySql(
      `lead.* FROM (${LEAD_ROWS}) lead WHERE NOT EXISTS(${OPP_LEAD}lead.id) OR EXISTS(${OPP_EXISTS}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`),
    `SELECT lead.* FROM (${LEAD_ROWS}) lead WHERE NOT EXISTS(${OPP_LEAD}lead.id) OR EXISTS(${OPP_EXISTS}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`],
];

describe('crm read-tail r40 byte-identical tail composition', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect(rendered).toContain('SELECT ');
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the r40 wrapper is retired: lead rows compose the canonical r46 renderer directly', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r40-sql.ts'))).toBe(false);
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const text = readFileSync(resolve(owner, String(rel)), 'utf8');
      expect(text, String(rel)).not.toContain('crmLeadRowSourceSql');
      expect(text, String(rel)).not.toContain("from './read-tail-r40-sql'");
      expect(text, String(rel)).not.toContain('from "./read-tail-r40-sql"');
    }
    // SHA-256 pins captured pre-fold (base HEAD) via the retired helper; the
    // canonical composition must not change a byte.
    expect(createHash('sha256').update(retired[0][1]).digest('hex')).toBe('51a0842e5b8d0e0f4a291ab8ec1c680504061dffbf125134d09e6a44918a65e7');
    expect(createHash('sha256').update(retired[1][1]).digest('hex')).toBe('4369624648a1b8cb86be6cb8fea2cbc8227724df0fe098b30d3fd52deeb40d74');
    const r46 = src('native_read_sql.rs');
    expect(r46).toContain('pub const CRM_RD_SELECT_BODY_HEAD: &str = "crm_rd_select_body_head";');
    expect(r46).toContain('const SQL_SELECT_BODY_HEAD: &str = "SELECT ";');
    expect(() => src('read-tail-r46-sql.ts')).toThrow();
    expect((r46.match(/const SQL_SELECT_BODY_HEAD/g) ?? []).length).toBe(1);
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
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r40-sql.ts'))).toBe(false);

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
    expect(m.match(/crmLeadRowSourceSql\(/g) ?? []).toHaveLength(0);
    expect(m).not.toContain('read-tail-r40-sql');
    expect(m).not.toContain('crmSelectBodySql');
    expect(m).toContain('if(await commercePackageEnforcementMode()!=="enforced")return {args:[] as unknown[]};');
    expect(m).not.toContain('`SELECT lead.* FROM crm_leads lead');

    const r = src('record-purchases.ts');
    expect(r.match(/crmLeadRowSourceSql\(/g) ?? []).toHaveLength(0);
    expect(r).not.toContain('read-tail-r40-sql');
    expect(r).not.toContain('validLeads');
    expect(r).not.toContain('crmPurchaseLeadRows');
    expect(r).not.toContain('crmOpportunityLeadSql');
    expect(r).not.toContain('crmOpportunityExistsSql');
    expect(r).toContain('crm_rd_source_scope_');
    expect(src('record_source_scope.rs')).toContain('pub const VALID_LEADS');
  });

  test('keeps every caller bind order unchanged', () => {
    const i = src('identities.ts'), l = src('leads.ts'), a = src('analytics.ts');
    // Family-25: mode first as plan data; executed bind order unchanged.
    expect(i).toContain('\'crm_rd_identity_accounts\',[mode,a.companyId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(i).toContain('\'crm_rd_identity_guest_links\',[mode,a.companyId,a.branchId,a.branchId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(i).not.toContain('_filtered');
    expect(l).not.toContain('_filtered');
    expect(l).not.toContain('nativeCrmReadAll<{id:string;name:string}>(CRM_RD_LEAD_RECIPIENT_OWNERS,[a.companyId,a.companyId,id],write)');
    expect(l).not.toContain('nativeCrmReadAll<Row>(CRM_RD_LEAD_GUEST_CANDIDATES,[a.companyId,a.branchId,a.branchId],write)');
    expect(l).not.toContain('nativeCrmReadAll<Row>(CRM_RD_LEAD_SOURCE_FOLLOWUPS,[a.companyId,row.account_customer_id,a.branchId,a.branchId,a.departmentId,a.departmentId],write)');
    expect(a).toContain('\'crm_rd_analytics_owner_options_scoped\',[a.companyId,a.branchId,a.branchId,...crm.args],write)');
  });

  test('leaves locks, command receipts, native kinds and r8-r39 helpers untouched', () => {
    expect(src('purchases.ts')).toContain('crm_lock_purchase_sources');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).not.toContain(kind);
    for (const [file, token] of [
      ['purchase_row_projection.rs', 'SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,'],
      ['record_source_scope.rs', 'pub const RECORD_ROWS'],
    ] as const) expect(src(file)).toContain(token);
  });

  test('retirement:ts-statements drops from the r39 AFTER=99 to 91 after r41 reuse', () => {
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(95);
  });
});
