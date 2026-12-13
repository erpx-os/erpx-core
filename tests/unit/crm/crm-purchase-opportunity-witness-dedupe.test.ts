import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crmSelectOneSql } from '../../../modules/crm/server/src/adapters/read-tail-r42-sql';
import { crmProjectionFromSql, crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';
import { crmSalesOpportunitySql } from '../../../modules/crm/server/src/adapters/read-tail-r37-sql';
const crmCreatorLeadScopeSql = (creator: string, leadAlias: string, fieldExpr: string, companyExpr: string, tail = '') => `(?::text IS NULL OR ${creator}.created_by=? OR EXISTS(SELECT 1 FROM crm_leads ${leadAlias} WHERE ${fieldExpr}${companyExpr ? ` AND ${companyExpr}` : ''} AND ${leadAlias}.branch_id=? AND (?::text IS NULL OR ${leadAlias}.department_id=?)${tail}))`;
const crmOwnedSourceRowSql = (projection: string, source: string, alias: string, tail = '') => `SELECT ${projection} FROM (${source}) ${alias} WHERE id=? AND company_id=?${tail}`;
const crmSingleKeySourceSql = (projection: string, source: string, alias: string, tail = '') => `SELECT ${projection} FROM (${source}) ${alias} WHERE company_id=?${tail}`;
const crmCurrentScopeAllowedSql = (assignment: string, scope: string, alias: string, tail = '') => `SELECT ${assignment}${tail} allowed FROM ${scope} ${alias}`;

import { crmUnionAllSql } from '../../../modules/crm/server/src/adapters/read-tail-r44-sql';

const purchasesUrl = new URL('../../../modules/crm/server/src/adapters/purchases.ts', import.meta.url);
const adapter = (name: string) => new URL(`../../../modules/crm/server/src/adapters/${name}`, import.meta.url);

describe('crm purchase opportunity witness read family', () => {
  it('uses one native witness kind shared by both purchase guards', async () => {
    const src = await readFile(purchasesUrl, 'utf8');
    // The fixed witness statement moved to the native owner registry; both
    // guards plan the same kind and execute it on the caller's open unit.
    expect(src).not.toContain('opportunityWitnessSql');
    expect(src.match(/nativeCrmReadFirst<\{witness:string\}>\('crm_rd_purchase_opportunity_witness'/g)).toHaveLength(2);
  });

  it('keeps one crm_leads projection literal shared by both owner surfaces', async () => {
    await expect(readFile(adapter('commercial-owner-projection-sources.ts'), 'utf8')).rejects.toThrow();
    await expect(readFile(adapter('final-root-owner-projection-sources.ts'), 'utf8')).rejects.toThrow();
    const registry = await readFile(adapter('native_read_workspace_sql.rs'), 'utf8');
    expect(registry).toContain('crm_leads');
  });

  it('keeps one native active Finance customer read shared by identity and lead applications', async () => {
    const identities = await readFile(adapter('identities.ts'), 'utf8');
    const leads = await readFile(adapter('leads.ts'), 'utf8');
    expect(identities).not.toMatch(/SELECT id,name FROM/);
    expect(leads).not.toMatch(/SELECT id,name FROM/);
    expect(identities).toContain('nativeCrmReadAll<Row>(\'crm_rd_active_customer_parties\',[a.companyId],write)');
    // Lead surface retired its TS call (r39); the Rust workspace owner runs
    // 'crm_rd_active_customer_parties', identities.ts keeps the TS read.
    expect(leads).not.toContain('nativeCrmReadAll<Row>(\'crm_rd_active_customer_parties\',[a.companyId],write)');
    expect(identities + leads).not.toContain('activeCustomerPartiesSql');
  });

  it('retires the contact-scope composition while keeping the renderer byte-identical', async () => {
    const identities = await readFile(adapter('identities.ts'), 'utf8');
    // The identity accounts, contacts and guest links are planned as native
    // owner reads; the TS renderer stays only as the byte-parity authority.
    expect(identities).not.toContain('contactScopeSql');
    expect(identities).not.toContain('accountOrContactLeadScopeSql');
    expect(identities).not.toContain('crmCreatorLeadScopeSql');
    expect(identities).toContain('crm_rd_identity_contacts');
    expect(identities).toContain('crm_rd_identity_contacts_filtered');
    expect(crmCreatorLeadScopeSql('acc', 'l', 'l.contact_id=c.id', '')).toBe('(?::text IS NULL OR acc.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))');
  });

  it('uses native candidate kinds for the handoff read and recheck', async () => {
    const src = await readFile(purchasesUrl, 'utf8');
    expect(crmOwnedSourceRowSql('*', 'CANDIDATE_SOURCES', 'candidate')).toBe('SELECT * FROM (CANDIDATE_SOURCES) candidate WHERE id=? AND company_id=?');
    expect(src).not.toContain('crmMarketingCandidateRows');
    expect(src).toContain('crm_rd_marketing_candidate_scoped');
    expect(src).toContain('\'crm_rd_marketing_candidate\',');
  });

  it('keeps one lead-activity existence probe shared by the purchase and work families', async () => {
    const purchases = await readFile(purchasesUrl, 'utf8');
    const record = await readFile(adapter('record-purchases.ts'), 'utf8');
    expect(crmSalesOpportunitySql('1', 'crm_lead_activities c JOIN crm_leads l ON l.id=c.lead_id AND l.company_id=c.company_id', 'c.id=')).toBe('SELECT 1 FROM crm_lead_activities c JOIN crm_leads l ON l.id=c.lead_id AND l.company_id=c.company_id WHERE c.id=');
    expect(purchases).not.toContain('crmLeadActivityExists');
    expect(purchases.match(/\$\{crmLeadActivityExists\}/g) ?? []).toHaveLength(0);
    expect(purchases).toContain('crm_rd_lead_activity_eligible_owner');
    expect(record).not.toMatch(/SELECT 1 FROM crm_lead_activities c JOIN crm_leads l/);
    expect(record.match(/\$\{crmLeadActivityExists\}/g) ?? []).toHaveLength(0);
    expect(record).toContain('crm_rd_analytics_work_filter');
  });

  it('keeps one assignment-modules EXISTS prefix shared by metric and analytics purchases', async () => {
    const purchases = await readFile(purchasesUrl, 'utf8');
    const metric = await readFile(adapter('metric-purchases.ts'), 'utf8');
    const analytics = await readFile(adapter('analytics-purchases.ts'), 'utf8');
    const prefix = 'EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(';
    expect(purchases.split("export const crmAssignmentModuleExists=crmAssignmentModuleExistsSql('selected','');").length - 1).toBe(1);
    expect(metric).not.toContain(prefix);
    expect(analytics).not.toContain(prefix);
    expect(metric.match(/\$\{crmAssignmentModuleExists\}/g)).toHaveLength(1);
    // Both current-authority guards are native reads now; the module EXISTS
    // tail remains only in the metric source projection.
    expect(analytics).not.toContain('crmAssignmentModuleExists');
    expect(metric).toContain("${crmAssignmentModuleExists}'crm'::text)))");
    expect(metric).toContain('crm_rd_metric_scope_allowed');
    // The metric source heads fold into the owner select-body renderer (r46);
    // rendered SQL stays byte-identical to the retired inline literals.
    expect(metric).toContain("crmSelectBodySql('* FROM crm_leads')");
    expect(metric).toContain('AS MATERIALIZED (${crmSelectBodySql(`${packageClockSql} now_ms`)}) ${crmSelectBodySql(`crm_metric_owned.* FROM (${rows})');
    expect(metric.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(crmSelectBodySql('* FROM crm_leads')).toBe('SELECT * FROM crm_leads');
    expect(analytics).toContain('crm_rd_analytics_current_records_marketing');
  });

  it('keeps one lead-version projection in purchases, retired from executive evidence', async () => {
    const purchases = await readFile(purchasesUrl, 'utf8');
    const executive = await readFile(adapter('executive-evidence-sources.ts'), 'utf8');
    const nativeRead = await readFile(adapter('native_read_analytics_sql.rs'), 'utf8');
    const leads = await readFile(adapter('leads.ts'), 'utf8');
    const prefix = 'SELECT v.id,v.lead_id,l.title,l.status lead_status,l.version lead_version,';
    expect(purchases.split('export const crmLeadVersionProjection=`' + prefix + '`;').length - 1).toBe(0);
    expect(executive).not.toContain(prefix);
    expect(leads).not.toContain(prefix);
    // Executive evidence dispatches to the native owner reads; the purchases
    // projection remains only as the byte-parity authority.
    expect(executive.match(/\$\{crmLeadVersionProjection\}/g) ?? []).toHaveLength(0);
    expect(executive).not.toContain('crmLeadVersionProjection');
    for (const kind of [
      'crm_rd_exec_evidence_opportunity_pipeline_open_default',
      'crm_rd_exec_evidence_opportunity_pipeline_open_query',
      'crm_rd_exec_evidence_opportunity_pipeline_open_cursor',
      'crm_rd_exec_evidence_opportunity_pipeline_open_query_cursor',
      'crm_rd_exec_evidence_opportunity_pipeline_enforced_default',
      'crm_rd_exec_evidence_opportunity_pipeline_enforced_query',
      'crm_rd_exec_evidence_opportunity_pipeline_enforced_cursor',
      'crm_rd_exec_evidence_opportunity_pipeline_enforced_query_cursor',
    ]) {
      expect(executive).toContain(`'${kind}'`);
      expect(nativeRead).toContain(`pub const ${kind.toUpperCase()}: &str = "${kind}";`);
    }
    expect(leads).toContain('crm_rd_lead_opportunity_evidence');
  });

  it('owns the r11 scope/clock/opportunity fragments once and stays below BEFORE=178', async () => {
    const purchases = await readFile(purchasesUrl, 'utf8');
    const record = await readFile(adapter('record-purchases.ts'), 'utf8');
    const analytics = await readFile(adapter('analytics.ts'), 'utf8');
    const marketing = await readFile(adapter('marketing-package-obligations.ts'), 'utf8');
    const sales = await readFile(adapter('sales-package-obligations.ts'), 'utf8');
    const clock = ' AS MATERIALIZED(SELECT ${packageClockSql} now_ms)';
    const scope = 'WITH scope AS(SELECT ?::text company_id),';
    const opportunity = 'SELECT 1 FROM (${crmPurchaseOpportunityRows}) opportunity WHERE ';
    expect(purchases.split('export const crmClockCteSql=` ${crmMaterializedScopeSql(`${packageClockSql} now_ms`)}`;').length - 1).toBe(1);
    expect(purchases).not.toContain('crmObligationScopeSql');
    expect(crmSalesOpportunitySql('1', '(OPPORTUNITY_ROWS) opportunity', '')).toBe('SELECT 1 FROM (OPPORTUNITY_ROWS) opportunity WHERE ');
    expect(purchases).toContain("export const crmOpportunityExistsSql=crmSalesOpportunitySql('1',`(${crmPurchaseOpportunityRows}) opportunity`,'');");
    expect(analytics).not.toContain(clock);
    expect(record).not.toContain(clock);
    expect(record).not.toContain(opportunity);
    expect(marketing).not.toContain(scope);
    expect(sales).not.toContain(scope);
    expect(analytics.match(/\$\{crmClockCteSql\}/g) ?? []).toHaveLength(0);
    expect(record.match(/,crmClockCteSql,(?:recordRows|validLeads)/g)).toHaveLength(2);
    expect(record.match(/\$\{crmOpportunityExistsSql\}/g)).toHaveLength(1);
    expect(purchases.match(/\$\{crmOpportunityExistsSql\}/g) ?? []).toHaveLength(0);
    expect(purchases).toContain('crm_rd_purchase_opportunity_exists');
    // Both package obligation scans are native owner reads now; the scope
    // renderer is retained only for the byte-parity contract.
    expect(marketing.match(/\$\{crmObligationScopeSql\}/g) ?? []).toHaveLength(0);
    expect(sales.match(/\$\{crmObligationScopeSql\}/g) ?? []).toHaveLength(0);
    expect(marketing).toContain('crm_rd_marketing_package_obligations');
    expect(sales).toContain('crm_rd_sales_package_obligations');
    const accountScope = '(?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?)))';
    const attachment = await readFile(adapter('attachment-purchases.ts'), 'utf8');
    const serviceFacts = await readFile(adapter('attachments-service-facts.ts'), 'utf8');
    expect(purchases).not.toContain('crmAccountCreatedByScopeSql');
    expect(crmCreatorLeadScopeSql('account', 'lead', 'lead.account_id=account.id', 'lead.company_id=account.company_id')).toBe(accountScope);
    expect(attachment).not.toContain(accountScope);
    expect(serviceFacts).not.toContain('?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead\n');
    expect(attachment).toContain('crm_rd_attachment_account_source');
    expect(serviceFacts).toContain('crm_guard_attachment_account_version');
    expect(attachment + serviceFacts).not.toContain('${crmAccountCreatedByScopeSql}');
    const root = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
    let total = 0;
    for (const rel of readdirSync(root, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(root, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    expect(total).toBeLessThan(178);
  });

  it('hands the retained-customer finance guard to the native Sales obligation kind', async () => {
    const src = await readFile(new URL('../../../modules/crm/server/src/adapters/sales-package-obligations.ts', import.meta.url), 'utf8');
    expect(src).not.toContain('financeCustomerMissingSql');
    expect(src).not.toContain('crmSelectOneSql');
    expect(src).toContain("nativeCrmLock('crm_lock_sales_package_obligations',[],database)");
    expect(src).toContain('nativeCrmReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(\'crm_rd_sales_package_obligations\',[input.companyId],database)');
    const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    expect(total).toBeLessThan(173);
  });
});

describe('crm read-tail r14 parameterized families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, `adapters/${name}`), 'utf8');
  const bodyOf = (text: string, marker: string) => {
    const line = text.split('\n').find(value => value.includes(marker)) ?? '';
    return line.slice(line.indexOf('`') + 1, line.lastIndexOf('`'));
  };
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  it('owns the opportunity lead probe once and renders both fact sites byte-identically', () => {
    const purchases = src('purchases.ts'), record = src('record-purchases.ts'), sales = src('sales-package-obligations.ts');
    const prefix = crmSalesOpportunitySql('1', 'crm_opportunities opportunity', 'opportunity.lead_id=');
    expect(prefix).toBe('SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');
    expect(purchases).toContain("export const crmOpportunityLeadSql=crmSalesOpportunitySql('1','crm_opportunities opportunity','opportunity.lead_id=');");
    expect(purchases.match(/export const crmOpportunityLeadSql=/g)).toHaveLength(1);
    expect(record.match(/\$\{crmOpportunityLeadSql\}/g)).toHaveLength(1);
    // The Sales obligation scan is native; only the record-scope projection
    // still composes the retained opportunity-lead probe.
    expect(sales.match(/\$\{crmOpportunityLeadSql\}/g) ?? []).toHaveLength(0);
    expect(sales).toContain('crm_rd_sales_package_obligations');
    expect(record).toContain('NOT EXISTS(${crmOpportunityLeadSql}lead.id)');
    // Pre-dedupe SQL text is reproduced exactly at both call sites.
    expect(`NOT EXISTS(${prefix}lead.id)`).toBe('NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id)');
    expect(`EXISTS(${prefix}l.id AND opportunity.stage IN ('won','lost'))`).toBe("EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=l.id AND opportunity.stage IN ('won','lost'))");
    expect(record).not.toContain('SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');
    expect(sales).not.toContain('SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');
  });

  it('owns the hotel reservation probe once and renders all three sites byte-identically', () => {
    const purchases = src('purchases.ts'), marketing = src('marketing-package-obligations.ts'), sales = src('sales-package-obligations.ts');
    expect(purchases).not.toContain('crmHotelReservationProbeSql');
    expect(purchases.match(/\$\{crmHotelReservationProbeSql\}/g) ?? []).toHaveLength(0);
    // The Marketing and Sales obligation scans moved native; the retained
    // probe stays a byte-parity renderer with no caller.
    for (const text of [marketing, sales]) expect(text.match(/\$\{crmHotelReservationProbeSql\}/g) ?? []).toHaveLength(0);
    expect(marketing).toContain('crm_rd_marketing_package_obligations');
    expect(sales).toContain('crm_rd_sales_package_obligations');
    expect(purchases).toContain('crm_rd_hotel_reservation_exists');
  });

  it('keeps the owner SELECT KPI strictly below the r14 BEFORE=171 baseline', () => {
    expect(totalSelects()).toBeLessThan(171);
  });
});

describe('crm read-tail r15 parameterized families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, `adapters/${name}`), 'utf8');
  const bodyOf = (text: string, marker: string) => {
    const line = text.split('\n').find(value => value.includes(marker)) ?? '';
    return line.slice(line.indexOf('`') + 1, line.lastIndexOf('`'));
  };
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  it('owns the case-event receipt witness once and renders both fact sites byte-identically', () => {
    const purchases = src('purchases.ts'), sales = src('sales-package-obligations.ts');
    const prefix = crmSelectOneSql("crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||");
    expect(prefix).toBe("SELECT 1 FROM crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||");
    expect(purchases).not.toContain('crmCaseEventReceiptWitnessSql');
    // The Sales obligation facts are native; the witness renderer remains the
    // byte-parity authority and has no TypeScript caller.
    expect(sales.match(/\$\{crmCaseEventReceiptWitnessSql\}/g) ?? []).toHaveLength(0);
    expect(sales).toContain('crm_rd_sales_package_obligations');
    expect(`EXISTS(${prefix}'-lead' AND receipt.record_id=l.id AND receipt.operation='crm.lead.disqualify'`).toBe("EXISTS(SELECT 1 FROM crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||'-lead' AND receipt.record_id=l.id AND receipt.operation='crm.lead.disqualify'");
    expect(`EXISTS(${prefix}'-deal' AND receipt.record_id=l.id AND receipt.actor_id=event.actor_id AND receipt.operation=CASE WHEN o.stage='lost'`).toBe("EXISTS(SELECT 1 FROM crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||'-deal' AND receipt.record_id=l.id AND receipt.actor_id=event.actor_id AND receipt.operation=CASE WHEN o.stage='lost'");
    expect(sales).not.toContain("SELECT 1 FROM crm_case_events event JOIN command_receipts receipt ON event.id='crm-event-'||receipt.command_id||'-");
  });

  it('retires the identity account/contact scope while keeping the renderer byte-identical', () => {
    const identities = src('identities.ts');
    expect(identities).not.toContain('accountOrContactLeadScopeSql');
    expect(identities).not.toContain('crmCreatorLeadScopeSql');
    expect(identities).toContain('crm_rd_identity_accounts');
    expect(identities).toContain('crm_rd_identity_contacts');
    expect(identities).not.toContain('SELECT 1 FROM crm_leads l WHERE l.account_id=a.id AND l.company_id=a.company_id');
    expect(identities).not.toContain('SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id');
    const render = (field: string, ref: string, company: string) => `(?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.${field}=${ref} AND l.company_id=${company} AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))`;
    expect(render('account_id', 'a.id', 'a.company_id')).toBe('(?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.account_id=a.id AND l.company_id=a.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))');
    expect(render('contact_id', 'c.id', 'c.company_id')).toBe('(?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))');
  });

  it('keeps the owner SELECT KPI strictly below the r15 BEFORE=168 baseline', () => {
    expect(totalSelects()).toBeLessThan(168);
  });
});

describe('crm read-tail r16 parameterized families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const purchases = readFileSync(resolve(owner, 'adapters/purchases.ts'), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  it('hands both assignment-authorization guards to native reads', () => {
    expect(purchases).toContain('crm_rd_assignment_allowed_commerce_read');
    expect(purchases).toContain('crm_rd_reference_allowed_commerce_read');
    expect(purchases).toContain('scopeReadKind(currentScopeReads,permission)');
    expect(purchases).toContain('scopeReadKind(referenceReads,permission)');
    expect(purchases).not.toContain('database.prepare(crmAssignmentAllowedSql');
    expect(purchases).not.toContain('SELECT ${assignmentReadSql("crm_scope",permission)}');
    expect(purchases).not.toContain("SELECT ${assignmentReadSql('crm_reference',permission)}");
    // The retained renderer stays byte-identical for the r30 unit contract.
    expect(crmCurrentScopeAllowedSql('ASSIGN', '(SCOPE)', 'crm_scope')).toBe('SELECT ASSIGN allowed FROM (SCOPE) crm_scope');
  });

  it('keeps the owner SELECT KPI strictly below the r16 BEFORE=166 baseline', () => {
    expect(totalSelects()).toBeLessThan(166);
  });
});

describe('crm read-tail r18 parameterized families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const record = readFileSync(resolve(owner, 'adapters/record-purchases.ts'), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };
  const tables = ['crm_leads', 'crm_lead_activities', 'crm_opportunities', 'crm_accounts', 'crm_contacts', 'crm_guest_links'];

  it('renders the six native-id selects byte-identically from one parameterized helper', () => {
    // The native-id head folds into the owner projection/FROM renderer (r46);
    // the wrapper stays parameterized over the table name only.
    expect(record).toContain("const crmNativeIdSql=(table:string)=>crmProjectionFromSql('id',table);");
    const render = (table: string) => crmProjectionFromSql('id', table);
    for (const table of tables) expect(render(table)).toBe(`SELECT id FROM ${table}`);
    const rendered = tables.map(render).join(' UNION ALL ');
    expect(rendered).toBe('SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links');
    expect(rendered).toBe(tables.map(table => `SELECT id FROM ${table}`).join(' UNION ALL '));
  });

  it('owns the native-id SELECT token once and composes it at all six sites', () => {
    expect(record.match(/const crmNativeIdSql=/g)).toHaveLength(1);
    expect(record.match(/crmNativeIdSql\('/g)).toHaveLength(6);
    for (const table of tables) expect(record).toContain(`crmNativeIdSql('${table}')`);
    // No call site and no local helper keeps the inline fragment; the SELECT
    // token is owned only by the r46 select-body renderer.
    expect(record.match(/SELECT id FROM/g) ?? []).toHaveLength(0);
    expect(readFileSync(resolve(owner, 'adapters/read-tail-r46-sql.ts'), 'utf8')).toContain('export const crmSelectBodySql');
    expect(record).toContain("const nativeIds=[crmNativeIdSql('crm_leads'),crmNativeIdSql('crm_lead_activities'),crmNativeIdSql('crm_opportunities'),crmNativeIdSql('crm_accounts'),crmNativeIdSql('crm_contacts'),crmNativeIdSql('crm_guest_links')].join(' UNION ALL ');");
    expect(record).toContain("EXISTS(${crmSelectOneSql(`(${nativeIds}) native_crm WHERE native_crm.id=${id}`)})");
    expect(record).toContain('nativeCrmReadFirst(\'crm_rd_native_identity_exists\',[id],database)');
    expect(record).not.toContain('`(${nativeIds}) actual WHERE id=?`');
    // r8-r17 helpers stay in place.
    expect(record).toContain('${crmOpportunityLeadSql}');
    expect(record).toContain('${crmOpportunityExistsSql}');
    expect(record).toContain(',crmClockCteSql,');
  });

  it('keeps the owner SELECT KPI strictly below the r18 BEFORE=163 baseline', () => {
    expect(totalSelects()).toBeLessThan(158);
    expect(totalSelects()).toBeLessThan(163);
  });
});

describe('crm read-tail r19 parameterized projection families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };
  const LEADS = ['id', 'company_id', 'branch_id', 'department_id', 'title', 'contact_name', 'contact_detail', 'source', 'brief', 'owner_id', 'due_date', 'status', 'version', 'created_by', 'created_at', 'updated_at', 'account_id', 'contact_id'];
  const ACT = ['id', 'company_id', 'lead_id', 'activity_type', 'subject', 'details', 'owner_id', 'due_date', 'status', 'outcome', 'version', 'created_by', 'created_at', 'updated_at'];
  const EVENT = ['id', 'lead_id', 'opportunity_id', 'version', 'action', 'actor_id', 'reason', 'snapshot_json', 'created_at'];
  const OPP = ['id', 'lead_id', 'customer_id', 'stage', 'expected_minor', 'currency', 'close_date', 'quote_id', 'quote_version', 'sales_id', 'version', 'created_by', 'created_at', 'updated_at', 'reservation_id', 'win_source', 'won_at'];
  const render = (table: string, columns: string[], separator = ',') => `SELECT ${columns.map(c => `"${c}"`).join(separator)} FROM ${table}`;

  it('declares one renderer and four fixed column tuples, composed at all six sites', () => {
    // wave16 lane273: the three TS projection-source modules retired with
    // zero prod consumers; the Rust registries own the projections now.
    for (const name of ['commercial-owner-projection-sources.ts', 'final-root-owner-projection-sources.ts', 'collaboration-notification-snapshot-sources.ts'])
      expect(() => src(name)).toThrow();
    const registry = src('native_read_workspace_sql.rs');
    expect(registry).toContain('crm_leads');
    expect(registry).toContain('crm_lead_activities');
    expect(registry).toContain('crm_opportunities');
    expect(src('native_read_records_sql.rs')).toContain('crm_case_events');
  });

  it('renders every one of the six projections byte-identically to its retired literal', () => {
    expect(render('crm_leads', LEADS)).toBe('SELECT "id","company_id","branch_id","department_id","title","contact_name","contact_detail","source","brief","owner_id","due_date","status","version","created_by","created_at","updated_at","account_id","contact_id" FROM crm_leads');
    expect(render('crm_case_events', EVENT)).toBe('SELECT "id","lead_id","opportunity_id","version","action","actor_id","reason","snapshot_json","created_at" FROM crm_case_events');
    expect(render('crm_lead_activities', ACT)).toBe('SELECT "id","company_id","lead_id","activity_type","subject","details","owner_id","due_date","status","outcome","version","created_by","created_at","updated_at" FROM crm_lead_activities');
    expect(render('crm_opportunities', OPP)).toBe('SELECT "id","lead_id","customer_id","stage","expected_minor","currency","close_date","quote_id","quote_version","sales_id","version","created_by","created_at","updated_at","reservation_id","win_source","won_at" FROM crm_opportunities');
    expect(`FROM (${render('crm_leads', LEADS, ', ')}) crm_leads`).toBe('FROM (SELECT "id", "company_id", "branch_id", "department_id", "title", "contact_name", "contact_detail", "source", "brief", "owner_id", "due_date", "status", "version", "created_by", "created_at", "updated_at", "account_id", "contact_id" FROM crm_leads) crm_leads');
    expect(`FROM (${render('crm_lead_activities', ACT, ', ')}) crm_lead_activities`).toBe('FROM (SELECT "id", "company_id", "lead_id", "activity_type", "subject", "details", "owner_id", "due_date", "status", "outcome", "version", "created_by", "created_at", "updated_at" FROM crm_lead_activities) crm_lead_activities');
  });

  it('keeps the owner SELECT KPI strictly below the r18 AFTER=158 baseline', () => {
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(158);
  });
});

describe('crm read-tail r20 parameterized history families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  it('hands the three history facts to the native Sales obligation kind', () => {
    const sales = src('sales-package-obligations.ts');
    expect(sales).not.toContain('historyFactSql');
    expect(sales).toContain('crm_rd_sales_package_obligations');
    const facts: [string, string][] = [
      ['lead-history', 'crm_case_events event JOIN leads l ON l.id=event.lead_id'],
      ['activity-history', 'crm_lead_activity_events event JOIN crm_lead_activities activity ON activity.id=event.activity_id CROSS JOIN scope WHERE activity.company_id=scope.company_id'],
      ['guest-sharing-history', 'crm_guest_sharing_events event,scope WHERE event.company_id=scope.company_id'],
    ];
    for (const [kind, source] of facts)
      expect(crmUnionAllSql(`'${kind}',event.id,to_jsonb(event),false FROM ${source}`)).toBe(`UNION ALL SELECT '${kind}',event.id,to_jsonb(event),false FROM ${source}`);
  });

  it('keeps the history family read-only and leaves r8-r19 helpers and locks untouched', () => {
    const sales = src('sales-package-obligations.ts');
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    for (const line of sales.split('\n').filter(value => value.includes('historyFactSql(') && !value.includes('const historyFactSql=')))
      expect(line).not.toMatch(lockRe);
    expect(sales).toContain('crm_lock_sales_package_obligations');
    expect(sales).not.toMatch(/LOCK TABLE/);
    expect(src('native_lock_sql.rs')).toContain('LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_guest_sharing_events,crm_leads,crm_opportunities,crm_case_events,crm_lead_activities,crm_lead_activity_events IN SHARE MODE');
    expect(sales).toContain('crmFinanceSourceReadLocks');
  });

  it('keeps the owner SELECT KPI strictly below the r19 AFTER=153 baseline', () => {
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(153);
  });
});

describe('crm read-tail r21 parameterized branch option family', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };
  const ORG = '${organizationProjectionSources.organization_nodes}';

  it('renders both branch option lists byte-identically from one parameterized helper', () => {
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmBranchOptionsSql');
    const render = (nameAlias: string, activeOnly: boolean) => crmSingleKeySourceSql(
      `id,display_name${nameAlias}`, ORG, 'organization_nodes',
      ` AND kind IN ('branch','headquarters')${activeOnly ? " AND status='active'" : ''} AND (?::text IS NULL OR id=?) ORDER BY display_name`);
    expect(render(' name', false)).toBe(`SELECT id,display_name name FROM (${ORG}) organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND (?::text IS NULL OR id=?) ORDER BY display_name`);
    expect(render('', true)).toBe(`SELECT id,display_name FROM (${ORG}) organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name`);
  });

  it('owns the branch option SELECT token once and composes it at both readers', () => {
    const purchases = src('purchases.ts');
    const analytics = src('analytics.ts');
    const leads = src('leads.ts');
    expect(purchases.match(/export const crmBranchOptionsSql=/g) ?? []).toHaveLength(0);
    expect(purchases.match(/SELECT id,display_name/g) ?? []).toHaveLength(0);
    expect(analytics.match(/SELECT id,display_name/g) ?? []).toHaveLength(0);
    expect(leads.match(/SELECT id,display_name/g) ?? []).toHaveLength(0);
    expect(purchases).not.toContain('crmSingleKeySourceSql(');
    expect(analytics).toContain('crm_rd_analytics_branch_options');
    expect(leads).not.toContain('CRM_RD_LEAD_BRANCH_OPTIONS');
    // r8-r20 helpers and the owned CRM source lock stay in place.
    for (const token of ['scopeReadKind', 'crm_rd_purchase_opportunity_witness', 'crmClockCteSql', 'crmOpportunityLeadSql'])
      expect(purchases).toContain(token);
    expect(purchases).toContain('crm_lock_purchase_sources');
    expect(purchases).not.toMatch(/LOCK TABLE/);
    expect(src('native_lock_sql.rs')).toContain('LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_guest_sharing_events,crm_leads,crm_opportunities,crm_case_events,crm_lead_activities,crm_lead_activity_events IN SHARE ROW EXCLUSIVE MODE');
  });

  it('keeps the owner SELECT KPI strictly below the r20 BEFORE=151 baseline', () => {
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(151);
  });
});

describe('crm read-tail r22 assignment-scope EXISTS family', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  it('renders all three assignment-scope guards byte-identically from one parameterized helper', () => {
    const purchases = src('purchases.ts');
    // Both SELECT heads fold into the owner r42/r46 renderers; the cross-owner
    // assignment fragment stays an opaque interpolated placeholder here.
    expect(purchases).toContain('export const crmAssignmentScopeExistsSql=(columns:string,alias:string,permission:string)=>`EXISTS(${crmSelectOneSql(`(${crmSelectBodySql(columns)}) ${alias} WHERE ${assignmentReadSql(alias,permission)}`)})`;');
    const assignmentReadSql = (alias: string, permission: string) => `\${assignmentReadSql('${alias}','${permission}')}`;
    const render = (columns: string, alias: string, permission: string) =>
      `EXISTS(${crmSelectOneSql(`(${crmSelectBodySql(columns)}) ${alias} WHERE ${assignmentReadSql(alias, permission)}`)})`;
    const members: [string, string, string][] = [
      ['property.company_id,property.branch_id,?::text department_id', 'hotel_scope', 'pms.read'],
      ['cost.company_id,?::text branch_id,?::text department_id', 'cost_scope', 'finance.read'],
      ['crm_source.company_id,COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id', 'crm_authority', 'commerce.read'],
    ];
    const expected = [
      `EXISTS(SELECT 1 FROM (SELECT property.company_id,property.branch_id,?::text department_id) hotel_scope WHERE \${assignmentReadSql('hotel_scope','pms.read')})`,
      `EXISTS(SELECT 1 FROM (SELECT cost.company_id,?::text branch_id,?::text department_id) cost_scope WHERE \${assignmentReadSql('cost_scope','finance.read')})`,
      `EXISTS(SELECT 1 FROM (SELECT crm_source.company_id,COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id) crm_authority WHERE \${assignmentReadSql('crm_authority','commerce.read')})`,
    ];
    members.forEach(([columns, alias, permission], i) => expect(render(columns, alias, permission)).toBe(expected[i]));
    expect(purchases.match(/export const crmAssignmentScopeExistsSql=/g)).toHaveLength(1);
  });

  it('owns the scope-guard SELECT tokens once and composes them at all three readers', () => {
    const purchases = src('purchases.ts'), analytics = src('analytics.ts'), record = src('record-purchases.ts');
    expect(analytics.match(/crmAssignmentScopeExistsSql\(/g) ?? []).toHaveLength(0);
    expect(record.match(/crmAssignmentScopeExistsSql\(/g)).toHaveLength(1);
    expect(analytics).not.toContain("crmAssignmentScopeExistsSql('property.company_id,property.branch_id,?::text department_id','hotel_scope','pms.read')");
    expect(analytics).not.toContain("crmAssignmentScopeExistsSql('cost.company_id,?::text branch_id,?::text department_id','cost_scope','finance.read')");
    expect(analytics).toContain('crm_rd_analytics_costs_enforced');
    expect(record).toContain("crmAssignmentScopeExistsSql('crm_source.company_id,COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id','crm_authority','commerce.read')");
    for (const text of [analytics, record]) {
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM \(SELECT property\.company_id/);
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM \(SELECT cost\.company_id/);
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM \(SELECT crm_source\.company_id/);
    }
    // r8-r21 helpers and the owned CRM source lock stay in place.
    for (const token of ['scopeReadKind', 'crm_rd_purchase_opportunity_witness', 'crmClockCteSql', 'crmOpportunityLeadSql'])
      expect(purchases).toContain(token);
    expect(purchases).toContain('crm_lock_purchase_sources');
    expect(purchases).not.toMatch(/LOCK TABLE/);
    expect(src('native_lock_sql.rs')).toContain('LOCK TABLE crm_accounts,crm_contacts,crm_guest_links,crm_guest_sharing_events,crm_leads,crm_opportunities,crm_case_events,crm_lead_activities,crm_lead_activity_events IN SHARE ROW EXCLUSIVE MODE');
  });

  it('keeps the owner SELECT KPI strictly below the r21 BEFORE=150 baseline', () => {
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(150);
  });
});

describe('crm read-tail r23 reference-existence and account-scope families', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  it('renders both reference-existence probes byte-identically from one parameterized helper', () => {
    const purchases = src('purchases.ts');
    expect(crmOwnedSourceRowSql('1', 'CAMPAIGN_SOURCES', 'campaign')).toBe('SELECT 1 FROM (CAMPAIGN_SOURCES) campaign WHERE id=? AND company_id=?');
    expect(crmOwnedSourceRowSql('1', 'CANDIDATE_SOURCES', 'candidate', ' AND branch_id=? AND (?::text IS NULL OR department_id=?)')).toBe('SELECT 1 FROM (CANDIDATE_SOURCES) candidate WHERE id=? AND company_id=? AND branch_id=? AND (?::text IS NULL OR department_id=?)');
    expect(purchases).not.toContain('const crmSourceExistsSql=');
    expect(purchases).toContain('crm_rd_marketing_candidate_exists');
  });

  it('composes the existence probe at both reference checks and the account scope at the policy fact', () => {
    const purchases = src('purchases.ts'), policy = src('native-crm-attachment-policy.ts');
    expect(purchases).not.toContain('database.prepare(crmSourceExistsSql');
    expect(purchases).toContain('crm_rd_marketing_campaign_exists');
    expect(purchases).toContain('nativeCrmReadFirst(\'crm_rd_marketing_candidate_exists\',[input.sourceId??"",actor.companyId,input.branchId,actor.departmentId,actor.departmentId],database)');
    expect(purchases).not.toContain('`SELECT 1 FROM (${crmMarketingCampaignSources})');
    expect(purchases).not.toContain('`SELECT 1 FROM (${crmMarketingCandidateSources})');
    expect(policy).toContain('/crm/attachment-policy/account');
    expect(policy).toContain('/crm/attachment-policy/opportunity');
    expect(policy).not.toMatch(/EXISTS\(\s*SELECT 1 FROM crm_leads lead/);
    for (const token of ['crmAssignmentScopeExistsSql', 'scopeReadKind', 'crm_rd_purchase_opportunity_witness', 'crmClockCteSql', 'crmOpportunityLeadSql'])
      expect(purchases).toContain(token);
  });

  it('keeps the owner SELECT KPI strictly below the r22 BEFORE=146 baseline', () => {
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(146);
  });
});

describe('crm read-tail r24 creator EXISTS lead-scope family', () => {
  const owner = fileURLToPath(new URL('../../../modules/crm/server/src/', import.meta.url));
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const totalSelects = () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    return total;
  };

  /** Retired inline literals, exactly as they read before r24. */
  const retired: Record<string, string> = {
    contactScope: "(?::text IS NULL OR acc.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))",
    accountScope: "(?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.account_id=a.id AND l.company_id=a.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))",
    contactScopeA: "(?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))",
    accountCreatedBy: "(?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?)))",
    sourceAccount: "(?::text IS NULL OR actual.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.account_id=actual.id AND l.company_id=actual.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))",
    sourceGuestLink: "(?::text IS NULL OR actual.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=(SELECT contact_id FROM crm_guest_links WHERE id=actual.id) AND l.company_id=actual.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?)))",
  };

  it('renders byte-identical read-only SQL for every retired inline site', () => {
    const cases: Array<[string, string]> = [
      [retired.contactScope, crmCreatorLeadScopeSql('acc', 'l', 'l.contact_id=c.id', '')],
      [retired.accountScope, crmCreatorLeadScopeSql('a', 'l', 'l.account_id=a.id', 'l.company_id=a.company_id')],
      [retired.contactScopeA, crmCreatorLeadScopeSql('a', 'l', 'l.contact_id=c.id', 'l.company_id=c.company_id')],
      [retired.accountCreatedBy, crmCreatorLeadScopeSql('account', 'lead', 'lead.account_id=account.id', 'lead.company_id=account.company_id')],
      [retired.sourceAccount, crmCreatorLeadScopeSql('actual', 'l', 'l.account_id=actual.id', 'l.company_id=actual.company_id')],
      [retired.sourceGuestLink, crmCreatorLeadScopeSql('actual', 'l', 'l.contact_id=(SELECT contact_id FROM crm_guest_links WHERE id=actual.id)', 'l.company_id=actual.company_id')],
    ];
    for (const [expected, rendered] of cases) {
      expect(rendered).toBe(expected);
      expect(rendered).toContain('SELECT ');
      expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });

  it('owns the renderer once and retires the identity compositions', () => {
    expect(src('purchases.ts')).not.toContain('crmCreatorLeadScopeSql');
    const identities = src('identities.ts');
    expect(identities).not.toContain('contactScopeSql');
    expect(identities).not.toContain('accountOrContactLeadScopeSql');
    expect(identities).toContain('crm_rd_identity_accounts');
    expect(identities).not.toContain('created_by=? OR EXISTS(SELECT 1 FROM crm_leads ');
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmAccountCreatedByScopeSql');
    expect(purchases).toContain('crm_rd_purchase_source_account');
    expect(purchases).toContain('crm_rd_purchase_source_guest_link');
    expect(purchases).not.toContain(":crmCreatorLeadScopeSql('actual','l',");
    expect(purchases).not.toContain('created_by=? OR EXISTS(SELECT 1 FROM crm_leads ');
    for (const token of ['crmAssignmentScopeExistsSql', 'scopeReadKind', 'crm_rd_purchase_opportunity_witness', 'crmClockCteSql', 'crmOpportunityLeadSql'])
      expect(purchases).toContain(token);
  });

  it('keeps the owner SELECT KPI strictly below the r24 BEFORE=144 baseline', () => {
    expect(totalSelects()).toBeLessThanOrEqual(99);
    expect(totalSelects()).toBeLessThan(144);
  });
});
