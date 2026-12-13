import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmProjectionFromSql, crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';
import { crmSalesOpportunitySql } from '../../../modules/crm/server/src/adapters/read-tail-r37-sql';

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

/** Retired inline SELECT heads and the exact text each one rendered at the
 *  r45 AFTER=57 baseline. Expected strings are written out, not derived from
 *  the helper, so a head, tail, bind or whitespace regression fails the byte
 *  oracle. The renderer only moves the shared "SELECT <projection> FROM" scaffold;
 *  every projection, predicate, ORDER tail and bind stays at its call site. */
const retired = [
  {
    name: 'r28 case-event history head',
    file: 'read-tail-r28-sql.ts',
    rendered: crmProjectionFromSql('*', 'crm_case_events WHERE lead_id=? ORDER BY created_at DESC,id DESC'),
    sql: 'SELECT * FROM crm_case_events WHERE lead_id=? ORDER BY created_at DESC,id DESC',
  },
  {
    name: 'r28 case-event create snapshot head',
    file: 'read-tail-r28-sql.ts',
    rendered: crmProjectionFromSql('snapshot_json::text snapshot_json', "crm_case_events WHERE id=? AND lead_id=? AND action='create' AND actor_id=?"),
    sql: "SELECT snapshot_json::text snapshot_json FROM crm_case_events WHERE id=? AND lead_id=? AND action='create' AND actor_id=?",
  },
  {
    name: 'r28 opportunity evidence source probe',
    file: 'read-tail-r28-sql.ts',
    rendered: crmProjectionFromSql('lead_id', 'crm_opportunities WHERE id=?'),
    sql: 'SELECT lead_id FROM crm_opportunities WHERE id=?',
  },
  {
    name: 'r28 opportunity existence probe',
    file: 'read-tail-r28-sql.ts',
    rendered: crmProjectionFromSql('1', 'crm_opportunities WHERE lead_id=?'),
    sql: 'SELECT 1 FROM crm_opportunities WHERE lead_id=?',
  },
  {
    name: 'r36 opportunity-with-lead source anchor',
    file: 'read-tail-r36-sql.ts',
    rendered: crmProjectionFromSql('1', 'crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id AND lead.company_id=?'),
    sql: 'SELECT 1 FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id AND lead.company_id=?',
  },
  {
    name: 'r37 qualified Sales opportunity head',
    file: 'read-tail-r37-sql.ts',
    rendered: crmSalesOpportunitySql('1', 'crm_lead_activities c JOIN crm_leads l ON l.id=c.lead_id', 'c.id='),
    sql: 'SELECT 1 FROM crm_lead_activities c JOIN crm_leads l ON l.id=c.lead_id WHERE c.id=',
  },
] as const;

describe('crm read-tail r46 byte-identical projection/FROM head', () => {
  test.each(retired)('$name reproduces its retired inline literal byte-for-byte', ({ rendered, sql }) => {
    expect(rendered).toBe(sql);
    expect((rendered.match(/SELECT /g) ?? []).length).toBe(1);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the projection/FROM head folds into the single owner select-body plan', () => {
    const helper = src('read-tail-r46-sql.ts');
    expect(helper.match(/crmProjectionFromSql =/g)).toHaveLength(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(1);
    expect(crmProjectionFromSql('id', 'accounts a WHERE a.id=?')).toBe('SELECT id FROM accounts a WHERE a.id=?');
    expect(crmProjectionFromSql('1', 'crm_leads lead WHERE lead.id=? ORDER BY lead.id')).toBe(
      'SELECT 1 FROM crm_leads lead WHERE lead.id=? ORDER BY lead.id',
    );
  });

  test('consumer helpers route their former inline heads through the one renderer', () => {
    const r37 = src('read-tail-r37-sql.ts');
    for (const [name, text] of [['r37', r37]] as const) {
      expect(text).toContain('crmProjectionFromSql');
      expect(text).toContain("'./read-tail-r46-sql'");
      expect(text).toContain('crmProjectionFromSql(');
      expect(text).not.toContain('`SELECT ${projection} FROM crm_case_events WHERE');
      expect(text).not.toContain('`SELECT ${projection} FROM crm_opportunities WHERE');
      expect(text).not.toContain('`SELECT ${projection} FROM crm_opportunities opportunity JOIN crm_leads');
      expect(text).not.toContain('`SELECT ${projection} FROM ${from} WHERE ${tail}`');
      void name;
    }
    expect(r37.match(/crmProjectionFromSql\(/g)).toHaveLength(1);
    expect((r37.match(/SELECT /g) ?? []).length).toBe(0);
  });

  test('every retired call site keeps its projection, tail, binds and ORDER BY verbatim', () => {
    const leads = src('leads.ts'), purchases = src('purchases.ts');
    // The lead case-event history read moved to the native owner with the
    // retired projection, single bind and ORDER BY; the purchases snapshot
    // call site still composes the TS helper. No TS history bridge remains.
    expect(leads).not.toContain('nativeCrmCaseEventHistory(a,id)');
    const native = src('crm_case_event_history_postgres.rs');
    expect(native).toContain('e.id,e.lead_id,e.opportunity_id,e.version,e.action,e.actor_id,e.reason,e.snapshot_json,e.created_at');
    expect(native).toContain('FROM crm_case_events e WHERE e.lead_id=$1 ORDER BY e.created_at DESC,e.id DESC');
    expect(purchases).toContain('crm_rd_case_event_create_snapshot');
    expect(purchases).not.toContain("crmCaseEventReadSql('snapshot_json::text snapshot_json',");
    expect(leads).toContain('crm_rd_opportunity_lead');
    expect(leads).not.toContain("crmOpportunityProbeSql('lead_id','id=?')");
    expect(purchases).toContain('crm_rd_opportunity_lead_exists');
    expect(leads).not.toContain('SELECT * FROM crm_case_events WHERE lead_id=?');
    expect(purchases).not.toContain('SELECT snapshot_json::text snapshot_json FROM crm_case_events');
    expect(leads).not.toContain('SELECT lead_id FROM crm_opportunities WHERE id=?');
    expect(purchases).not.toContain('SELECT 1 FROM crm_opportunities WHERE lead_id=?');

    expect(src('attachment-purchases.ts')).toContain('crm_rd_attachment_opportunity_source');
    expect(src('attachment-read.ts')).toContain('crm_rd_attachment_opportunity_image');
    expect(purchases).toContain('crmSalesOpportunitySql(');
    expect(src('native-crm-sales-projection.ts')).not.toContain('crmSalesOpportunitySql(');
    expect(src('native-crm-sales-projection.ts')).toContain('/crm/sales-projection/opportunity-counts');
    expect(src('sales_projection_postgres.rs')).toContain('COUNTS_SQL');
    expect(src('record-purchases.ts')).not.toContain('crmSalesOpportunitySql(');
    expect(src('record-purchases.ts')).toContain('crm_rd_analytics_work_filter');
  });

  test('leaves crmSelectOneSql/crmUnionAllSql, locks, receipts and cross-owner exports untouched', () => {
    expect(src('read-tail-r42-sql.ts')).toContain('export const crmSelectOneSql = (body: string) => `SELECT 1 FROM ${body}`');
    expect(src('read-tail-r44-sql.ts')).toContain('export const crmUnionAllSql = (body: string) => `UNION ALL ${crmSelectBodySql(body)}`');
    expect(src('sales-package-obligations.ts')).toContain('crm_rd_sales_package_obligations');
    expect(src('sales-package-obligations.ts')).not.toContain('crm_lead_activity_events event JOIN command_receipts receipt');
    expect(src('purchases.ts')).toContain('crm_lock_purchase_sources');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    expect(src('purchases.ts')).toContain('@erpx/pms-server/public/crm-purchase-sources');
  });

  test.each([
    ['id', 'accounts a WHERE a.id=?'],
    ['1', 'crm_leads lead WHERE lead.id=? ORDER BY lead.id'],
    ['l.*', 'crm_contacts c JOIN crm_accounts a ON a.id=c.account_id WHERE c.id=?'],
    ['DISTINCT l.owner_id id', 'crm_leads l ORDER BY name'],
  ])('the fold renders byte-identically to the select-body plan for %#', (projection, from) => {
    expect(crmProjectionFromSql(projection, from)).toBe(crmSelectBodySql(`${projection} FROM ${from}`));
    expect(crmProjectionFromSql(projection, from)).toBe(`SELECT ${projection} FROM ${from}`);
  });

  test('the lead records reader is a native owner read', () => {
    const leads = src('leads.ts');
    expect(leads).toContain('crm_rd_lead_records');
    expect(leads).not.toContain('db.prepare(');
    expect(leads).not.toContain('crmSelectBodySql(');
    expect((leads.match(/SELECT /g) ?? []).length).toBe(0);
  });

  test('retirement:ts-statements folds the projection/FROM head (40 -> 39)', () => {
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(40);
  });
});
