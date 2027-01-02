import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
const workflow = vi.hoisted(() => ({ assertion: vi.fn(), assertionPlan: vi.fn() }));
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({ assertion: workflow.assertion, assertionPlan: workflow.assertionPlan }));
vi.mock('@erpx/commercial-server/public/purchase-boundary-client', async importOriginal => {
  const actual = await importOriginal<Record<string, unknown>>();
  return { ...actual, commercePackageEnforcementMode: async () => 'enforced' };
});
vi.mock('@erpx/commercial-server/public/development-package-enforcement', async importOriginal => {
  const actual = await importOriginal<Record<string, unknown>>();
  return { ...actual, commercePackageEnforcementMode: async () => 'enforced' };
});
import { purchasedCapabilityPredicate } from '@erpx/commercial-server/public/purchased-capability-sql';
import { assignmentReadSql } from '@erpx/identity-access-server/public/record-source-authority';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
import { commercialOwnerProjectionSources as identity_accessProjectionSources } from "@erpx/identity-access-server/public/commercial-owner-projection-sources";
import { commercialOwnerProjectionSources as people_payrollProjectionSources } from "@erpx/people-payroll-server/public/commercial-owner-projection-sources";
// Lane 264: prod salesRecipientEligibility retired; local copy is the byte
// oracle for the native eligibility statements.
const salesRecipientEligibility = async (scopeAlias: 'o' | 'c' | 'l' = 'o', ownerColumn: 'c.owner_id' | 'l.owner_id' | 'a.user_id' = 'c.owner_id') =>
  `EXISTS(SELECT 1 FROM (${await identity_accessProjectionSources.assignments()}) a JOIN (${people_payrollProjectionSources.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${people_payrollProjectionSources.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`.replaceAll('o.', `${scopeAlias}.`).replaceAll('c.owner_id', ownerColumn);
import {
  nativeCrmReadAll,
  nativeCrmReadFirst,
  nativeCrmGuard,
  crmCurrentAuthorityGuards,
} from '../../../modules/crm/server/src/adapters/native-crm-read';
import { nativeCrmCollaborationLead } from '../../../modules/crm/server/src/adapters/native-crm-collaboration-lead';
import { nativeCrmAttachmentAccountPolicy, nativeCrmAttachmentOpportunityPolicy } from '../../../modules/crm/server/src/adapters/native-crm-attachment-policy';

import { commercialOwnerProjectionSources as organizationProjectionSources } from '../../support/organization-commercial-projection-oracle';
import { crmMarketingCandidateSources } from '@erpx/marketing-server/adapters/crm-purchase-sources';
const crmSelectBodySql = (body: string) => `SELECT ${body}`;
const HEAD = 'SELECT ';;
import { crmHotelReservationSources } from '@erpx/pms-server/public/crm-purchase-sources';
const crmCommerceOrderSources = /const SQL_CRM_ORDER_SOURCES: &str =\s*"([^"]*)";/.exec(readFileSync(resolve(__dirname, '../../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8'))?.[1] ?? '';
import { crmLeadProjectionScope } from '../../../modules/crm/server/src/adapters/record-purchases';
import { audit } from '../../../scripts/testing/ts-sql-execution-audit';


// wave16 lane273: TS helpers retired (zero prod consumers); local inline
// oracles keep the byte-identical expected SQL pinned against the Rust
// registries in native_read_*_sql.rs.
const crmJsonbAggregateSql = (body: string) => `SELECT jsonb_agg(to_jsonb(${body}`;
const crmOwnedSourceRowSql = (projection: string, source: string, alias: string, tail = '') => `SELECT ${projection} FROM (${source}) ${alias} WHERE id=? AND company_id=?${tail}`;
const crmOpportunitySourceAnchorSql = (projection: string, tail: string) => `SELECT ${projection} FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id${tail}`;
const crmSelectExprSql = (body: string) => `SELECT (${body}`;
const crmClockedReadSql = (clock: string, body: string) => `WITH ${clock} SELECT ${body}`;
const crmAccountReadAnchor = (projection: string, tail: string, exists = false) => { const read = `SELECT ${projection}${tail}`; return exists ? `EXISTS(${read})` : read; };
const crmAccountAttachmentSourceSql = (rows: string, scope: string) => crmAccountReadAnchor(`jsonb_build_object('account',to_jsonb(account)-'version'-'updated_at','native',native.witness)::text`, `\n FROM crm_accounts account JOIN (${rows}) native ON native.id=account.id AND native.company_id=account.company_id\n WHERE account.id=? AND account.company_id=? AND ${scope}`);
const crmAccountPolicyReadSql = (scope: string) => crmAccountReadAnchor('account.company_id,account.version', `\n    FROM crm_accounts account\n    WHERE account.id=? AND account.company_id=?\n      AND ${scope}`);
const crmAccountVersionGuardSql = (scope: string) => crmAccountReadAnchor('1', ` FROM crm_accounts account\n    WHERE account.id=? AND account.company_id=? AND account.version=? AND ${scope}`, true);
const crmAccountImageReadSql = (contacts: string, leads: string, native: string) => crmAccountReadAnchor(`jsonb_build_object('account',to_jsonb(account),\n  'contacts',(${contacts}),\n  'leads',(${leads}),\n  ${native})::text image,\n  account.finance_party_id customer_id,NULL::text quote_id,NULL::text sales_id,NULL::text reservation_id`, ' FROM crm_accounts account WHERE account.id=? AND account.company_id=?');
const crmOpportunityOwnerAnchor = (projection: string, predicates: string, exists = false) => { const read = `SELECT ${projection} FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id${predicates}`; return exists ? `EXISTS(${read})` : read; };
const crmOpportunityOwnerReadSql = (eligible: string) => crmOpportunityOwnerAnchor(`l.company_id,l.branch_id,l.department_id,l.owner_id,o.version,\n      CASE WHEN ${eligible} THEN 1 ELSE 0 END owner_eligible\n   `, `\n    WHERE o.id=? AND l.company_id=?\n      AND (?::text IS NULL OR l.branch_id=?)\n      AND (?::text IS NULL OR l.department_id=?)`);
const crmOpportunityOwnerGuardSql = (eligible: string) => crmOpportunityOwnerAnchor('1', `\n      WHERE o.id=? AND l.company_id=? AND o.version=? AND l.owner_id=?\n        AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)\n        AND ${eligible}`, true);
const crmOpportunityProbeSql = (projection: string, predicate: string) => `SELECT ${projection} FROM crm_opportunities WHERE ${predicate}`;
const crmCreatorLeadScopeSql = (creator: string, leadAlias: string, fieldExpr: string, companyExpr: string, tail = '') => `(?::text IS NULL OR ${creator}.created_by=? OR EXISTS(SELECT 1 FROM crm_leads ${leadAlias} WHERE ${fieldExpr}${companyExpr ? ` AND ${companyExpr}` : ''} AND ${leadAlias}.branch_id=? AND (?::text IS NULL OR ${leadAlias}.department_id=?)${tail}))`;
const crmCurrentScopeAllowedSql = (assignment: string, scope: string, alias: string, tail = '') => `SELECT ${assignment}${tail} allowed FROM ${scope} ${alias}`;
const crmDistinctOwnerSql = (body: string) => `SELECT DISTINCT ${body}`;
const crmCaseEventLeadReadSql = (columns: string, predicates: string, crmWhere: string, tail = '') => `SELECT ${columns} FROM crm_case_events event JOIN crm_leads l ON l.id=event.lead_id WHERE l.company_id=? AND ${predicates} AND ${crmWhere}${tail}`;
const actorScopeSql = `(SELECT ?::text company_id,?::text branch_id,?::text department_id)`;
const crmAccountCreatedByScopeSql = crmCreatorLeadScopeSql('account', 'lead', 'lead.account_id=account.id', 'lead.company_id=account.company_id');
const crmHotelReservationProbeSql = `SELECT 1 FROM (${crmHotelReservationSources}) reservation`;
const crmLeadVersionProjection = `SELECT v.id,v.lead_id,l.title,l.status lead_status,l.version lead_version,`;
const crmBranchOptionsSql = (nameAlias: string, activeOnly: boolean) => `SELECT id,display_name${nameAlias} FROM (${organizationProjectionSources.organization_nodes}) organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters')${activeOnly ? " AND status='active'" : ''} AND (?::text IS NULL OR id=?) ORDER BY display_name`;

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
// Family-18: the purchase-row fragment texts retired from purchases.ts to
// the Rust fragment consts; extract them as the byte oracle for the
// workspace/purchase registries below. The assignment fragments stay as
// local frozen oracles over the cross-owner assignmentReadSql renderer.
const rustRow = (macro: string) => src('purchase_row_projection.rs').match(new RegExp(`macro_rules! ${macro} \\{ \\(\\) => \\{ r#"([\\s\\S]*?)"# \\}; \\}`))?.[1] ?? '';
const accountRows = rustRow('crm_account_rows');
const contactRows = rustRow('crm_contact_rows');
const leadRows = rustRow('crm_lead_rows');
const activityRows = rustRow('crm_activity_rows');
const opportunityRows = rustRow('crm_opportunity_rows');
const guestLinkRows = rustRow('crm_guest_link_rows');
const oppLeadHead = rustRow('crm_opportunity_lead_head');
const oppExistsHead = `SELECT 1 FROM (${opportunityRows}) opportunity WHERE `;
const clockCteText = src('record_source_scope.rs').match(/macro_rules! crm_clock_cte \{ \(\) => \{ r#"([\s\S]*?)"# \}; \}/)?.[1] ?? '';
const moduleExistsText = `EXISTS(${HEAD}1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(`;
const assignmentScopeExistsText = async (columns: string, alias: string, permission: string) => `EXISTS(${HEAD}1 FROM (${HEAD}${columns}) ${alias} WHERE ${await assignmentReadSql(alias, permission)})`;
const identityOracle: Record<string, string> = {};
for (const m of readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src/adapters/control_read_plan.rs'), 'utf8').matchAll(/pub const SQL_([A-Z0-9_]+): &str =\s*"((?:[^"\\]|\\.)*)";/g))
  identityOracle[`pc_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');

/** Every kind in the lead and purchase-witness read family, with the exact
 *  positional bind count registered by the Rust owner. */
const family = [
  ['crm_rd_lead_campaign_options', 1],
  ['crm_rd_lead_currency', 1],
  ['crm_rd_lead_recipient_owners', 3],
  ['crm_rd_active_customer_parties', 1],
  ['crm_rd_lead_quotes', 4],
  ['crm_rd_lead_sales', 2],
  ['crm_rd_lead_guest_candidates', 3],
  ['crm_rd_lead_guest_reservations', 4],
  ['crm_rd_lead_source_orders', 6],
  ['crm_rd_lead_source_followups', 6],
  ['crm_rd_opportunity_lead', 1],
  ['crm_rd_purchase_opportunity_exists', 2],
  ['crm_rd_purchase_opportunity_witness', 2],
  ['crm_rd_marketing_assignment_allowed', 1],
  ['crm_rd_marketing_candidate_scoped', 6],
  ['crm_rd_case_event_create_snapshot', 3],
  ['crm_rd_marketing_candidate', 2],
  ['crm_rd_marketing_campaign_exists', 2],
] as const;

const envKey = 'ERPX_NATIVE_CRM_CONFIG';
const original = process.env[envKey];
const plannedSql = 'SELECT lead_id FROM crm_lead_activities WHERE id=? AND company_id=?';
const stubFetch = (payload: unknown, status = 200) => {
  const fetchMock = vi.fn(async () => ({
    status,
    body: { cancel: vi.fn(async () => undefined) },
    json: async () => payload,
  }));
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
};

beforeEach(() => {
  setIdentityControlReadForTest(async kind => ({ sql: identityOracle[kind] ?? '', values: [] }));
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44994',
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
  });
});
afterEach(() => {
  setIdentityControlReadForTest(undefined);
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  vi.unstubAllGlobals();
});

const fakeDb = () => {
  const bound: unknown[][] = [];
  const prepared: string[] = [];
  let batched: { sql: string; values: unknown[] }[] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
      };
    },
    async batch(statements: { __sql?: string; __values?: unknown[] }[]) {
      batched = statements.map((s) => ({ sql: s.__sql ?? prepared[0] ?? '', values: s.__values ?? bound[0] ?? [] }));
      return [{ results: [{ lead_id: 'lead-1' }], success: true, meta: { changes: 0, duration: 0 } }];
    },
    async exec() { return { count: 0, duration: 0 }; },
  };
  return { db, bound, prepared, get batched() { return batched; } };
};

describe('native CRM caller-unit read plan', () => {
  it('exposes an allow-listed CRM_RD_* kind with no SQL on the wire', () => {
    expect(src('native_read_sql.rs')).toContain('crm_rd_collab_notification_lead');
  });

  it('plans the owner read in Rust and runs it on the caller unit', async () => {
    const fetchMock = stubFetch({ data: { statements: [{ sql: plannedSql, values: ['activity-1', 'company'] }] } });
    const { db } = fakeDb();
    const row = await nativeCrmReadFirst<{ lead_id: string }>('crm_rd_collab_notification_lead', ['activity-1', 'company'], db as never);
    expect(row).toEqual({ lead_id: 'lead-1' });
    const [url, init] = fetchMock.mock.calls[0] as unknown as [URL, RequestInit];
    expect(String(url)).toContain('/api/v1/holdings/acme/crm/command-plan');
    const body = JSON.parse(init.body as string) as { kind: string; values: unknown[] };
    expect(body.kind).toBe('crm_rd_collab_notification_lead');
    expect(body.values).toEqual(['activity-1', 'company']);
    expect(JSON.stringify(body)).not.toContain('SELECT');
  });

  it('collaboration-lead HTTP client rejects an unbounded activity id before any transport', async () => {
    const actor = { holdingSlug: 'acme', holdingId: 'h001', companyId: 'company', assignmentId: 'a1', authority: undefined, scope: { kind: 'holding' } } as never;
    await expect(nativeCrmCollaborationLead(actor, '')).rejects.toMatchObject({ status: 422 });
    await expect(nativeCrmCollaborationLead(actor, 'bad\nid')).rejects.toMatchObject({ status: 422 });
  });

  it('collaboration-lead HTTP client fails closed when the native transport is not configured', async () => {
    const actor = { holdingSlug: 'acme', holdingId: 'h001', companyId: 'company', assignmentId: 'a1', authority: undefined, scope: { kind: 'holding' } } as never;
    delete process.env[envKey];
    await expect(nativeCrmCollaborationLead(actor, 'activity-1')).rejects.toMatchObject({ status: 503 });
  });

  it('attachment-policy HTTP client rejects unbounded facts before any transport', async () => {
    const actor = { holdingSlug: 'acme', holdingId: 'h001', companyId: 'company', assignmentId: 'a1', authority: undefined, scope: { kind: 'holding' } } as never;
    const account = { targetId: 'account-1', companyId: 'company', branchId: null, userId: 'user-1', departmentId: null };
    await expect(nativeCrmAttachmentAccountPolicy(actor, { ...account, targetId: '' })).rejects.toMatchObject({ status: 422 });
    await expect(nativeCrmAttachmentAccountPolicy(actor, { ...account, userId: 'bad\nid' })).rejects.toMatchObject({ status: 422 });
    await expect(nativeCrmAttachmentAccountPolicy(actor, { ...account, companyId: 'other-company' })).rejects.toMatchObject({ status: 422 });
    await expect(nativeCrmAttachmentOpportunityPolicy(actor, { targetId: 'bad\nid', companyId: 'company', branchId: null, departmentId: null })).rejects.toMatchObject({ status: 422 });
  });

  it('attachment-policy HTTP client fails closed when the native transport is not configured', async () => {
    const actor = { holdingSlug: 'acme', holdingId: 'h001', companyId: 'company', assignmentId: 'a1', authority: undefined, scope: { kind: 'holding' } } as never;
    delete process.env[envKey];
    await expect(nativeCrmAttachmentAccountPolicy(actor, { targetId: 'account-1', companyId: 'company', branchId: null, userId: 'user-1', departmentId: null })).rejects.toMatchObject({ status: 503 });
    await expect(nativeCrmAttachmentOpportunityPolicy(actor, { targetId: 'opportunity-1', companyId: 'company', branchId: null, departmentId: null })).rejects.toMatchObject({ status: 503 });
  });

  it('fails closed when the native transport is not configured', async () => {
    delete process.env[envKey];
    await expect(nativeCrmReadAll('crm_rd_collab_notification_lead', ['activity-1', 'company'], fakeDb().db as never))
      .rejects.toMatchObject({ status: 503 });
  });

  it('registers every lead and purchase-witness kind in the Rust owner registry', () => {
    const rust = src('native_read_lead_sql.rs');
    for (const [kind] of family) expect(rust).toContain(`"${kind}"`);
    expect(rust.match(/bind_count: \d+,/g)).toHaveLength(family.length);
    expect(rust).toContain('pub const READS: &[NativeReadStatement]');
  });

  it('plans a lead family read and executes it on the caller unit with the same binds', async () => {
    const planned = 'SELECT o.id,o.number,o.version,o.state FROM commerce_orders o WHERE o.company_id=? AND o.party_id=? AND o.branch_id=? AND o.department_id IS NOT DISTINCT FROM ?::text';
    const values = ['company', 'party', 'branch', null];
    const fetchMock = stubFetch({ data: { statements: [{ sql: planned, values }] } });
    const { db, prepared, bound } = fakeDb();
    await nativeCrmReadAll('crm_rd_lead_quotes', values, db as never);
    expect(prepared).toEqual([planned]);
    expect(bound).toEqual([values]);
    const [url, init] = fetchMock.mock.calls[0] as unknown as [URL, RequestInit];
    expect(String(url)).toContain('/api/v1/holdings/acme/crm/command-plan');
    expect(JSON.parse(init.body as string)).toEqual({ kind: 'crm_rd_lead_quotes', values, now: expect.any(Number) });
    expect(JSON.stringify(init.body)).not.toContain('SELECT');
  });

  it('keeps the retired SQL out of the lead and purchase adapters', () => {
    const leads = src('leads.ts'), purchases = src('purchases.ts');
    expect(leads).not.toContain('CRM_RD_LEAD_QUOTES');
    expect(leads).not.toContain('CRM_RD_LEAD_SALES');
    expect(leads).not.toContain('CRM_RD_LEAD_SOURCE_ORDERS');
    expect(leads).not.toContain('CRM_RD_LEAD_SOURCE_FOLLOWUPS');
    expect(leads).toContain("'crm_rd_opportunity_lead'");
    // Family-25: the enforcement mode travels as the leading plan value
    // and the planner selects the per-mode statement; leads.ts names no
    // filtered kind and holds no kind-selecting ternary.
    expect(leads).toContain("'crm_rd_lead_records',[mode,");
    expect(leads).not.toContain('_filtered');
    const identities = src('identities.ts');
    expect(identities).toContain("'crm_rd_identity_accounts',[mode,");
    expect(identities).toContain("'crm_rd_identity_contacts',[mode,");
    expect(identities).toContain("'crm_rd_identity_guest_links',[mode,");
    expect(identities).not.toContain('_filtered');
    expect(leads).not.toContain('CRM_RD_LEAD_RECORDS');
    expect(leads).not.toContain('CRM_RD_OPPORTUNITY_LEAD');
    expect(leads).not.toContain('crmGuestLinkReservationSourceSql(');
    expect(leads).not.toContain('crmCommerceOrderReadSql(');
    expect(leads).not.toContain('crmScopedDescListSql(');
    expect(purchases).toContain('crm_rd_purchase_opportunity_exists');
    expect(purchases).toContain('crm_rd_purchase_opportunity_witness');
    expect(purchases).toContain('crm_rd_marketing_candidate_scoped');
    expect(purchases).toContain('crm_rd_case_event_create_snapshot');
    expect(purchases).not.toContain('opportunityWitnessSql');
    expect(purchases).not.toContain('crmMarketingCandidateRows');
  });

  it('pins the family bind counts next to the Rust declarations', () => {
    const rust = src('native_read_lead_sql.rs');
    for (const [kind, binds] of family) {
      const name = rust.split('\n').find(line => line.includes(`"${kind}"`))?.match(/CRM_RD_[A-Z_]+/)?.[0];
      expect(name, kind).toBeTruthy();
      expect(rust, kind).toMatch(new RegExp(`kind: ${name},\\s*sql: SQL_[A-Z_]+,\\s*bind_count: ${binds},`));
    }
  });
});

/* ------------------------------------------------------------------------- *
 * Workspace read and guard family (identities, records, attachments, analytics)
 * ------------------------------------------------------------------------- */

const relatedAgg = (alias: string, from: string) =>
  `${crmJsonbAggregateSql(`${alias}) ORDER BY ${alias}.id) FROM ${from}`)}`;
const nativeImage = (rows: string, predicate: string) =>
  `'native',(${crmJsonbAggregateSql(`native)) FROM (${rows}) native WHERE ${predicate}`)})`;
const accountImage = crmAccountImageReadSql(
  relatedAgg('contact', 'crm_contacts contact WHERE contact.account_id=account.id AND contact.company_id=account.company_id'),
  relatedAgg('lead', 'crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id'),
  nativeImage(accountRows, 'native.id=account.id AND native.company_id=account.company_id'),
);
const opportunityImage = crmOpportunitySourceAnchorSql(
  `jsonb_build_object('opportunity',to_jsonb(opportunity),'lead',to_jsonb(lead),'account',to_jsonb(account),'contact',to_jsonb(contact),
  'guestLinks',(${relatedAgg('link', 'crm_guest_links link WHERE link.company_id=lead.company_id AND link.contact_id=lead.contact_id')}),
  ${nativeImage(opportunityRows, 'native.id=lead.id AND native.company_id=lead.company_id')})::text image,
  opportunity.customer_id,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id`,
  `
  LEFT JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
  LEFT JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
  WHERE opportunity.id=? AND lead.company_id=?`,
);
const opportunitySource = crmOpportunitySourceAnchorSql(
  `jsonb_build_object('opportunity',to_jsonb(opportunity)-'version'-'updated_at','lead',to_jsonb(lead)-'version'-'updated_at','native',native.witness)::text\n`,
  ` JOIN (${opportunityRows}) native ON native.id=lead.id AND native.company_id=lead.company_id
 WHERE opportunity.id=? AND lead.company_id=? AND (?::text IS NULL OR lead.branch_id=?) AND (?::text IS NULL OR lead.department_id=?)`,
);
const accountSource = crmAccountAttachmentSourceSql(accountRows, `${crmAccountCreatedByScopeSql}`);
const clock = `report_clock${clockCteText}`;
const propertyOptions = async (access: boolean) => crmClockedReadSql(clock, `property.id,property.name FROM pms_properties property CROSS JOIN report_clock WHERE property.company_id=? AND (?::text IS NULL OR property.branch_id=?) ${access ? `AND ${purchasedCapabilityPredicate('property.company_id', 'pms.reservations', 'history', 'report_clock.now_ms')} AND ${await assignmentScopeExistsText('property.company_id,property.branch_id,?::text department_id', 'hotel_scope', 'pms.read')}` : ''} ORDER BY property.name`);
const nativeIdentity = 'SELECT 1 FROM (SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links) actual WHERE id=?';
const opportunityGuard = async () => crmOpportunityOwnerGuardSql(await salesRecipientEligibility('l', 'l.owner_id'));
const accountGuard = crmAccountVersionGuardSql(`${crmAccountCreatedByScopeSql}`);
const authorityGuard = async () => `(${crmSelectBodySql(`${await assignmentReadSql('crm_file_scope', 'commerce.sales')} FROM ${actorScopeSql} crm_file_scope`)})`;

const workspaceReads = async () => ([
  ['ATTACHMENT_ACCOUNT_IMAGE', 'crm_rd_attachment_account_image', accountImage, 2],
  ['ATTACHMENT_OPPORTUNITY_IMAGE', 'crm_rd_attachment_opportunity_image', opportunityImage, 2],
  ['ATTACHMENT_ACCOUNT_SOURCE', 'crm_rd_attachment_account_source', crmSelectExprSql(`${accountSource}) witness`), 7],
  ['ATTACHMENT_OPPORTUNITY_SOURCE', 'crm_rd_attachment_opportunity_source', crmSelectExprSql(`${opportunitySource}) witness`), 6],
  ['ANALYTICS_PROPERTY_OPTIONS', 'crm_rd_analytics_property_options', await propertyOptions(false), 3],
  ['ANALYTICS_PROPERTY_OPTIONS_SCOPED', 'crm_rd_analytics_property_options_scoped', await propertyOptions(true), 7],
  ['NATIVE_IDENTITY_EXISTS', 'crm_rd_native_identity_exists', nativeIdentity, 1],
] as const);
const workspaceGuards = async () => ([
  ['ATTACHMENT_ACCOUNT_VERSION', 'crm_guard_attachment_account_version', accountGuard, 8],
  ['ATTACHMENT_OPPORTUNITY_VERSION', 'crm_guard_attachment_opportunity_version', await opportunityGuard(), 8],
  ['ATTACHMENT_FILE_AUTHORITY', 'crm_guard_attachment_file_authority', await authorityGuard(), 6],
  ['ATTACHMENT_FILE_ACCOUNT_SOURCE', 'crm_guard_attachment_file_account_source', `(${accountSource})::jsonb=?::jsonb`, 8],
  ['ATTACHMENT_FILE_OPPORTUNITY_SOURCE', 'crm_guard_attachment_file_opportunity_source', `(${opportunitySource})::jsonb=?::jsonb`, 7],
] as const);

const readLiteral = (suffix: string) =>
  src('native_read_workspace_sql.rs').match(new RegExp(`const SQL_${suffix}: &str = r#"([\\s\\S]*?)"#;`))?.[1] ?? '';
const guardLiteral = (suffix: string) =>
  src('native_guard_sql.rs').match(new RegExp(`kind: CRM_GUARD_${suffix},[\\s\\S]*?condition: r#"([\\s\\S]*?)"#,`))?.[1] ?? '';

describe('native CRM workspace read registry', () => {
  beforeEach(() => {
    workflow.assertionPlan.mockReset();
    workflow.assertionPlan.mockReturnValue({
      withContext() { return this; },
      async run() { return { results: [], success: true, meta: { changes: 1, duration: 0 } }; },
    });
  });

  it('registers every workspace read kind with its exact bind count', async () => {
    const registry = src('native_read_workspace_sql.rs');
    for (const [suffix, kind, , binds] of await workspaceReads()) {
      expect(kind).toBe(`crm_rd_${suffix.toLowerCase()}`);
      expect(registry).toMatch(new RegExp(`pub const CRM_RD_${suffix}: &str\\s*=\\s*"${kind}";`));
      expect(registry).toMatch(new RegExp(`kind: CRM_RD_${suffix},\\s*sql: SQL_${suffix},\\s*bind_count: ${binds},`));
      expect(readLiteral(suffix).split('?').length - 1).toBe(binds);
    }
  });

  it('registers every workspace guard kind with its exact bind count', async () => {
    const registry = src('native_guard_sql.rs');
    for (const [suffix, kind, , binds] of await workspaceGuards()) {
      expect(kind).toBe(`crm_guard_${suffix.toLowerCase()}`);
      expect(registry).toContain(`pub const CRM_GUARD_${suffix}: &str = "${kind}";`);
      expect(registry).toMatch(new RegExp(`kind: CRM_GUARD_${suffix},[\\s\\S]*?bind_count: ${binds},`));
      expect(guardLiteral(suffix).split('?').length - 1).toBe(binds);
    }
  });

  it('keeps every retired literal byte-identical to the TypeScript renderer', async () => {
    for (const [suffix, , sql, binds] of await workspaceReads()) {
      expect(readLiteral(suffix), suffix).toBe(sql);
      expect(readLiteral(suffix).split('?').length - 1).toBe(binds);
    }
    for (const [suffix, , sql, binds] of await workspaceGuards()) {
      expect(guardLiteral(suffix), suffix).toBe(sql);
      expect(guardLiteral(suffix).split('?').length - 1).toBe(binds);
    }
  });

  it('plans the owner read in Rust and runs it on the caller unit with the same binds', async () => {
    const values = ['company', 'branch', 'branch', 'department', 'assignment', 'user', 'role'];
    const fetchMock = stubFetch({ data: { statements: [{ sql: plannedSql, values }] } });
    const { db, prepared, bound } = fakeDb();
    await nativeCrmReadAll('crm_rd_analytics_property_options_scoped', values, db as never);
    expect(prepared).toEqual([plannedSql]);
    expect(bound).toEqual([values]);
    const [url, init] = fetchMock.mock.calls[0] as unknown as [URL, RequestInit];
    expect(String(url)).toContain('/api/v1/holdings/acme/crm/command-plan');
    expect(JSON.parse(init.body as string)).toEqual({ kind: 'crm_rd_analytics_property_options_scoped', values, now: expect.any(Number) });
    expect(JSON.stringify(init.body)).not.toContain('SELECT');
  });

  it('plans the guard condition and hands it to the caller-unit assertion path', async () => {
    const values = ['account-1', 'company', 3, 'branch', 'user', 'branch', 'department', 'department'];
    const planned = 'EXISTS(SELECT 1 FROM crm_accounts account WHERE account.id=? AND account.company_id=? AND account.version=?)';
    const fetchMock = stubFetch({ data: { statements: [{ sql: planned, values }] } });
    const { db } = fakeDb();
    const guard = nativeCrmGuard('crm_guard_attachment_account_version', 'command-1', 'attachment-owner-0', values, db as never, 'company');
    await guard.run();
    expect(workflow.assertionPlan).toHaveBeenCalledWith(db, 'command-1', 'attachment-owner-0', { sql: planned, values });
    const [url, init] = fetchMock.mock.calls[0] as unknown as [URL, RequestInit];
    expect(String(url)).toContain('/api/v1/holdings/acme/crm/command-plan');
    expect(JSON.parse(init.body as string)).toEqual({ kind: 'crm_guard_attachment_account_version', values, now: expect.any(Number) });
  });

  it('registers the authority guard kinds with identity-identical conditions', () => {
    const registry = src('native_guard_sql.rs');
    const authorityGuards: Array<[string, number, string]> = [
      ['WORKFLOW_CONTEXT', 6, 'a16491f19581c09f922861a5fca304fc9a5445ad9bb4c87ba4e2e606eae4adb9'],
      ['WORKFLOW_ASSIGNMENT_VERSION', 7, '42cd0da86c36cddf59f2244094b5217c3df429282abb1f5bff29686863c48f8c'],
      ['IAM_CURRENT_AUTHORITY', 21, 'f89c859622dcafe1bfea89a642da2c828f36743e02c387c9b927e0be0d596a75'],
      ['HR_APPOINTMENT', 4, '2f451c09af61404c8bb9e67629be7f41c9d863dcaeff57d8e449e897ea3cc1ff'],
    ];
    for (const [suffix, binds, hash] of authorityGuards) {
      const kind = `crm_guard_${suffix.toLowerCase()}`;
      expect(registry).toContain(`pub const CRM_GUARD_${suffix}: &str = "${kind}";`);
      expect(registry).toMatch(new RegExp(`kind: CRM_GUARD_${suffix},[\\s\\S]*?bind_count: ${binds},`));
      const condition = guardLiteral(suffix);
      expect(condition.split('?').length - 1, suffix).toBe(binds);
      expect(createHash('sha256').update(condition).digest('hex'), suffix).toBe(hash);
    }
  });

  it('registers the bound locks and the assertion-clear write', () => {
    const locks = src('native_lock_sql.rs');
    const boundLocks: Array<[string, string, string, number]> = [
      ['WORKFLOW_ACTIVE_CONTEXT', 'crm_lock_workflow_active_context', 'SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE', 2],
      ['ASSIGNMENT_SHARE', 'crm_lock_assignment_share', 'SELECT id FROM assignments WHERE id=? FOR SHARE', 1],
      ['FINANCE_BOOK_PROJECTION_IMMEDIATE', 'crm_lock_finance_book_projection_immediate', 'SET CONSTRAINTS finance_book_projection IMMEDIATE', 0],
      ['FINANCE_BOOK_PROJECTION_DEFERRED', 'crm_lock_finance_book_projection_deferred', 'SET CONSTRAINTS finance_book_projection DEFERRED', 0],
      ['FINANCE_ALL_CONSTRAINTS_IMMEDIATE', 'crm_lock_finance_all_constraints_immediate', 'SET CONSTRAINTS ALL IMMEDIATE', 0],
    ];
    for (const [suffix, kind, sql, binds] of boundLocks) {
      expect(locks).toContain(`pub const CRM_LOCK_${suffix}: &str = "${kind}";`.replace(`&str = "${kind}"`, /_IMMEDIATE$|_DEFERRED$/.test(suffix) ? `&str =\n    "${kind}"` : `&str = "${kind}"`));
      expect(locks).toContain(`sql: "${sql}"`);
      expect(locks).toMatch(new RegExp(`kind: CRM_LOCK_${suffix},[\\s\\S]*?bind_count: ${binds},`));
    }
    const writes = src('native_read_sql.rs');
    expect(writes).toContain('pub const CRM_WRITE_COMMAND_ASSERTION_CLEAR: &str = "crm_write_command_assertion_clear";');
    expect(writes).toContain('DELETE FROM command_assertions WHERE command_id=?');
    expect(writes).toMatch(/kind: CRM_WRITE_COMMAND_ASSERTION_CLEAR,[\s\S]*?bind_count: 1,/);
  });

  it('builds authority guards in producer order with producer binds and conditionals', async () => {
    const fetchMock = stubFetch({ data: { statements: [{ sql: plannedSql, values: [] }] } });
    const { db } = fakeDb();
    const actor = {
      authority: { sessionId: 'session-1', revision: 9, assignmentVersion: 5 },
      iam: { queuedAssignmentVersion: 4, identityVersion: 7, emergencyUntil: 1700000000000, roleRevision: 2, hrAppointmentVersion: 3 },
      companyId: 'company', userId: 'user-1', assignmentId: 'assign-1', role: 'role-1', branchId: 'branch-1', departmentId: 'dept-1',
    };
    const descriptors = await crmCurrentAuthorityGuards(db as never, actor as never, 'command-1', 'company');
    const allCalls = fetchMock.mock.calls as unknown as Array<[URL, RequestInit]>;
    const lockBodies = allCalls.map(([url, init]) => ({ url: String(url), body: JSON.parse(init.body as string) as { kind: string; values: unknown[] } }));
    expect(lockBodies.map(call => [call.url, call.body.kind, call.body.values])).toEqual([
      [expect.stringContaining('/api/v1/holdings/acme/crm/lock-plan'), 'crm_lock_workflow_active_context', ['session-1', 'company']],
      [expect.stringContaining('/api/v1/holdings/acme/crm/lock-plan'), 'crm_lock_assignment_share', ['assign-1']],
    ]);
    const guards = descriptors.filter(item => (item as unknown as { __nativeWrite?: boolean }).__nativeWrite);
    expect(guards).toHaveLength(4);
    for (const guard of guards) await guard.run();
    expect(workflow.assertionPlan.mock.calls.map(call => [call[1], call[2]])).toEqual([
      ['command-1', 'work-context'],
      ['command-1', 'assignment-version'],
      ['command-1', 'iam-current-authority'],
      ['command-1', 'hr-appointment-current'],
    ]);
    const guardBodies = allCalls.slice(2).map(([, init]) => JSON.parse(init.body as string) as { kind: string; values: unknown[] });
    expect(guardBodies.map(body => [body.kind, body.values])).toEqual([
      ['crm_guard_workflow_context', ['session-1', 'company', 'user-1', 'assign-1', 9, 5]],
      ['crm_guard_workflow_assignment_version', ['assign-1', 5, 'user-1', 'role-1', 'company', 'branch-1', 'dept-1']],
      ['crm_guard_iam_current_authority', ['session-1', 'company', 'user-1', 4, 'assign-1', 4, 'assign-1', 'company', 'user-1', 7, 7, 1700000000000, 1700000000000, 7, 'company', 'user-1', 7, 'role-1', 'company', 2, 2]],
      ['crm_guard_hr_appointment', ['company', 'company', 3, 'user-1']],
    ]);
  });

  it('omits workflow locks and guards without authority and the HR guard without its version', async () => {
    const fetchMock = stubFetch({ data: { statements: [{ sql: plannedSql, values: [] }] } });
    const { db } = fakeDb();
    const actor = {
      authority: undefined,
      iam: { queuedAssignmentVersion: 4, identityVersion: 7, emergencyUntil: null, roleRevision: 2 },
      companyId: 'company', userId: 'user-1', assignmentId: 'assign-1', role: 'role-1', branchId: null, departmentId: null,
    };
    const descriptors = await crmCurrentAuthorityGuards(db as never, actor as never, 'command-2', 'company');
    expect(fetchMock).not.toHaveBeenCalled();
    const guards = descriptors.filter(item => (item as unknown as { __nativeWrite?: boolean }).__nativeWrite);
    expect(guards).toHaveLength(1);
    await guards[0]!.run();
    expect(workflow.assertionPlan.mock.calls.map(call => call[2])).toEqual(['iam-current-authority']);
    const body = JSON.parse(((fetchMock.mock.calls as unknown as Array<[URL, RequestInit]>)[0]!)[1].body as string) as { kind: string; values: unknown[] };
    expect(body).toMatchObject({ kind: 'crm_guard_iam_current_authority', values: [null, 'company', 'user-1', 4, 'assign-1', 4, 'assign-1', 'company', 'user-1', 7, 7, null, null, 7, 'company', 'user-1', 7, 'role-1', 'company', 2, 2] });
  });

  it('leaves no retired attachment, identity or analytics SQL in the adapters', () => {
    const read = src('attachment-read.ts');
    const purchase = src('attachment-purchases.ts');
    const service = src('attachments-service-facts.ts');
    const identities = src('identities.ts');
    const analytics = src('analytics.ts');
    expect(read).not.toContain('crmAccountImageReadSql');
    expect(read).not.toContain('crmOpportunitySourceAnchorSql');
    expect(purchase).not.toContain('database.prepare(crmSelectExprSql');
    expect(purchase).toContain("'crm_rd_attachment_account_source'");
    expect(purchase).toContain("'crm_guard_attachment_file_authority'");
    expect(purchase).not.toContain('CRM_RD_ATTACHMENT_');
    expect(purchase).not.toContain('CRM_GUARD_ATTACHMENT_FILE_');
    expect(service).toContain("'crm_guard_attachment_account_version'");
    expect(service).toContain("'crm_write_attachment_account_version_step'");
    expect(service).not.toContain('CRM_GUARD_ATTACHMENT_');
    expect(service).not.toContain('CRM_WRITE_ATTACHMENT_');
    expect(service).not.toContain('assertion(');
    expect(service).not.toContain('crmSelectOneSql');
    expect(identities).not.toContain('activeCustomerPartiesSql');
    expect(analytics).not.toContain('crmClockedReadSql(clock,`property.id');
  });
});

/* ------------------------------------------------------------------------- *
 * Purchase source, reference and policy read family
 * ------------------------------------------------------------------------- */

const purchaseReads = [
  ['ATTACHMENT_ACCOUNT_POLICY', 'crm_rd_attachment_account_policy', 7],
  ['ATTACHMENT_OPPORTUNITY_POLICY', 'crm_rd_attachment_opportunity_policy', 6],
  ['COMMAND_RECEIPT_EXISTS', 'crm_rd_command_receipt_exists', 5],
  ['OPPORTUNITY_LEAD_EXISTS', 'crm_rd_opportunity_lead_exists', 1],
  ['PURCHASE_SOURCE_LEAD', 'crm_rd_purchase_source_lead', 6],
  ['PURCHASE_SOURCE_ACTIVITY', 'crm_rd_purchase_source_activity', 6],
  ['PURCHASE_SOURCE_ACCOUNT', 'crm_rd_purchase_source_account', 7],
  ['PURCHASE_SOURCE_CONTACT', 'crm_rd_purchase_source_contact', 7],
  ['PURCHASE_SOURCE_GUEST_LINK', 'crm_rd_purchase_source_guest_link', 7],
  ['LEAD_ELIGIBLE_OWNER', 'crm_rd_lead_eligible_owner', 2],
  ['LEAD_ACTIVITY_ELIGIBLE_OWNER', 'crm_rd_lead_activity_eligible_owner', 2],
  ['HOTEL_RESERVATION_EXISTS', 'crm_rd_hotel_reservation_exists', 3],
  ['OPPORTUNITY_SALES_SOURCE', 'crm_rd_opportunity_sales_source', 7],
  ['OPPORTUNITY_RESERVATION_SOURCE', 'crm_rd_opportunity_reservation_source', 4],
  ['WORKSPACE_RECORD_SOURCE', 'crm_rd_workspace_record_source', 2],
  ['LEAD_BRANCH_OPTIONS', 'crm_rd_lead_branch_options', 3],
  ['ANALYTICS_BRANCH_OPTIONS', 'crm_rd_analytics_branch_options', 3],
  ['LEAD_OPPORTUNITY_EVIDENCE', 'crm_rd_lead_opportunity_evidence', 6],
] as const;

const purchaseScope = '(?::text IS NULL OR actual.branch_id=?) AND (?::text IS NULL OR actual.department_id=?)';
const purchaseSourceRows: Record<string, string> = {
  lead: leadRows, activity: activityRows, account: accountRows,
  contact: contactRows, 'guest-link': guestLinkRows,
};
const purchaseSourceLiteral = (kind: string) => {
  const identity = kind === 'account' ? 'l.account_id' : 'l.contact_id';
  const scope = kind === 'lead' || kind === 'activity' ? purchaseScope
    : crmCreatorLeadScopeSql('actual', 'l', `${identity}=${kind === 'guest-link' ? `(${crmSelectBodySql('contact_id FROM crm_guest_links WHERE id=actual.id')})` : 'actual.id'}`, 'l.company_id=actual.company_id');
  return crmOwnedSourceRowSql('id,company_id,branch_id,department_id,witness::text witness', purchaseSourceRows[kind]!, 'actual', ` AND ${scope}`);
};
const purchaseLiterals = async (): Promise<Record<string, string>> => ({
  ATTACHMENT_ACCOUNT_POLICY: crmAccountPolicyReadSql(crmAccountCreatedByScopeSql),
  ATTACHMENT_OPPORTUNITY_POLICY: crmOpportunityOwnerReadSql(await salesRecipientEligibility('l', 'l.owner_id')),
  COMMAND_RECEIPT_EXISTS: "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?",
  OPPORTUNITY_LEAD_EXISTS: crmOpportunityProbeSql('1', 'lead_id=?'),
  PURCHASE_SOURCE_LEAD: purchaseSourceLiteral('lead'),
  PURCHASE_SOURCE_ACTIVITY: purchaseSourceLiteral('activity'),
  PURCHASE_SOURCE_ACCOUNT: purchaseSourceLiteral('account'),
  PURCHASE_SOURCE_CONTACT: purchaseSourceLiteral('contact'),
  PURCHASE_SOURCE_GUEST_LINK: purchaseSourceLiteral('guest-link'),
  LEAD_ELIGIBLE_OWNER: `SELECT 1 FROM crm_leads l WHERE l.id=? AND l.company_id=? AND ${await salesRecipientEligibility('l', 'l.owner_id')}`,
  LEAD_ACTIVITY_ELIGIBLE_OWNER: `SELECT 1 FROM crm_lead_activities c JOIN crm_leads l ON l.id=c.lead_id AND l.company_id=c.company_id WHERE c.id=? AND c.company_id=? AND ${await salesRecipientEligibility('l', 'c.owner_id')}`,
  HOTEL_RESERVATION_EXISTS: `${crmHotelReservationProbeSql} WHERE id=? AND company_id=? AND branch_id=?`,
  OPPORTUNITY_SALES_SOURCE: crmOwnedSourceRowSql('id', crmCommerceOrderSources, 'actual', ' AND (?::text IS NULL OR branch_id=?) AND kind=? AND (?::text IS NULL OR department_id=?)'),
  OPPORTUNITY_RESERVATION_SOURCE: crmOwnedSourceRowSql('id', crmHotelReservationSources, 'actual', ' AND (?::text IS NULL OR branch_id=?) '),
  LEAD_BRANCH_OPTIONS: crmBranchOptionsSql('', true),
  ANALYTICS_BRANCH_OPTIONS: crmBranchOptionsSql(' name', false),
  LEAD_OPPORTUNITY_EVIDENCE: `${crmLeadVersionProjection}v.stage,v.expected_minor,v.currency,v.close_date,v.version opportunity_version
 FROM crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND v.id=? LIMIT 1`,
  WORKSPACE_RECORD_SOURCE: (() => {
    const validLeads = crmSelectBodySql(`lead.* FROM (${leadRows}) lead WHERE NOT EXISTS(${oppLeadHead}lead.id) OR EXISTS(${oppExistsHead}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`);
    const recordRows = `SELECT lead.id,'lead' kind,lead.id target_id,lead.company_id,lead.branch_id,lead.department_id,NULL::text created_by,NULL::text account_id,NULL::text contact_id FROM (${validLeads}) lead
 UNION ALL ${crmSelectBodySql(`activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM (${activityRows}) activity JOIN (${validLeads}) lead ON lead.id=(${crmSelectBodySql('lead_id FROM crm_lead_activities WHERE id=activity.id')}) AND lead.company_id=activity.company_id`)}
 UNION ALL ${crmSelectBodySql(`opportunity.id,'lead',lead.id,lead.company_id,lead.branch_id,lead.department_id,NULL,NULL,NULL FROM crm_opportunities opportunity JOIN (${validLeads}) lead ON lead.id=opportunity.lead_id`)}
 UNION ALL ${crmSelectBodySql(`account.id,'account',account.id,account.company_id,NULL,NULL,account.created_by,account.id,NULL FROM (${accountRows}) account`)}
 UNION ALL ${crmSelectBodySql(`contact.id,'contact',contact.id,contact.company_id,NULL,NULL,contact.created_by,NULL,contact.id FROM (${contactRows}) contact`)}
 UNION ALL ${crmSelectBodySql(`link.id,'guest-link',link.id,link.company_id,link.branch_id,NULL,link.created_by,NULL,native.contact_id FROM (${guestLinkRows}) link JOIN crm_guest_links native ON native.id=link.id`)}`;
    return crmOwnedSourceRowSql('kind,target_id', recordRows, 'actual');
  })(),
});

describe('native CRM purchase and policy read registry', () => {
  it('registers every retired purchase and policy kind with its exact bind count', () => {
    const registry = src('native_read_workspace_sql.rs');
    for (const [suffix, kind, binds] of purchaseReads) {
      expect(kind).toBe(`crm_rd_${suffix.toLowerCase()}`);
      expect(registry).toMatch(new RegExp(`pub const CRM_RD_${suffix}: &str\\s*=\\s*"${kind}";`));
      expect(registry).toMatch(new RegExp(`kind: CRM_RD_${suffix},\\s*sql: SQL_${suffix},\\s*bind_count: ${binds},`));
    }
  });

  it('keeps every retired purchase and policy literal byte-identical', async () => {
    const literals = await purchaseLiterals();
    for (const [suffix] of purchaseReads) {
      expect(readLiteral(suffix), suffix).toBe(literals[suffix]);
    }
  });

  it('leaves no retired purchase, record or policy SQL in the adapters', () => {
    const purchases = src('purchases.ts');
    const record = src('record-purchases.ts');
    const policy = src('native-crm-attachment-policy.ts');
    expect(purchases).not.toContain('SELECT 1 FROM command_receipts WHERE command_id=?');
    expect(purchases).not.toContain('crmOpportunityProbeSql(');
    expect(purchases).not.toContain("crmOwnedSourceRowSql('id,company_id,branch_id,department_id,witness::text witness'");
    expect(purchases).not.toContain("crmOwnedSourceRowSql('id',rows,'actual'");
    expect(purchases).not.toContain('${crmHotelReservationProbeSql} WHERE id=?');
    expect(purchases).not.toMatch(/\$\{crmLeadActivityExists\}\? AND c\.company_id=\?/);
    for (const [suffix, kind] of purchaseReads) {
      if (['ATTACHMENT_ACCOUNT_POLICY', 'ATTACHMENT_OPPORTUNITY_POLICY', 'LEAD_BRANCH_OPTIONS', 'ANALYTICS_BRANCH_OPTIONS', 'LEAD_OPPORTUNITY_EVIDENCE'].includes(suffix)) continue;
      // WORKSPACE_RECORD_SOURCE is registered only in the native Rust plan.
      if (suffix === 'WORKSPACE_RECORD_SOURCE') { expect(src('native_read_workspace_sql.rs')).toContain(kind); continue; }
      expect(purchases + record).toContain(`'${kind}'`);
    }
    expect(record).not.toContain("crmOwnedSourceRowSql('kind,target_id'");
    expect(policy).toContain('/crm/attachment-policy/account');
    expect(policy).toContain('/crm/attachment-policy/opportunity');
    expect(policy).not.toContain('crmAccountPolicyReadSql(');
    expect(policy).not.toContain('crmOpportunityOwnerReadSql(');
    expect(src('leads.ts')).not.toContain('CRM_RD_LEAD_BRANCH_OPTIONS');
    expect(src('leads.ts')).toContain('crm_rd_lead_opportunity_evidence');
    expect(src('analytics.ts')).toContain('crm_rd_analytics_branch_options');
  });
});

/* ------------------------------------------------------------------------- *
 * Access-guard read family (current assignment scope, references, candidate)
 * ------------------------------------------------------------------------- */

const accessLiteral = (suffix: string) =>
  src('native_read_access_sql.rs').match(new RegExp(`const SQL_${suffix}: &str = r#"([\\s\\S]*?)"#;`))?.[1] ?? '';
const scopeRead = async (alias: string, permission: string, tail = '') =>
  crmCurrentScopeAllowedSql(await assignmentReadSql(alias, permission), actorScopeSql, alias, tail);
const accessReads = async () => ([
  ['METRIC_SCOPE_ALLOWED', 'crm_rd_metric_scope_allowed', 7, await scopeRead('crm_metric_scope', 'commerce.read', ` AND EXISTS(${crmSelectBodySql(`1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('crm'::text)))`)}`)],
  ['ANALYTICS_CURRENT_COMMERCE_READ', 'crm_rd_analytics_current_commerce_read', 6, await scopeRead('report_scope', 'commerce.read')],
  ['ANALYTICS_CURRENT_RECORDS_MARKETING', 'crm_rd_analytics_current_records_marketing', 8, await scopeRead('report_scope', 'records.read', ` AND ${moduleExistsText}?::text)))`)],
  ['ANALYTICS_CURRENT_PMS_READ', 'crm_rd_analytics_current_pms_read', 6, await scopeRead('report_scope', 'pms.read')],
  ['ANALYTICS_CURRENT_FINANCE_READ', 'crm_rd_analytics_current_finance_read', 6, await scopeRead('report_scope', 'finance.read')],
  ['ASSIGNMENT_ALLOWED_COMMERCE_READ', 'crm_rd_assignment_allowed_commerce_read', 6, await scopeRead('crm_scope', 'commerce.read')],
  ['ASSIGNMENT_ALLOWED_COMMERCE_SALES', 'crm_rd_assignment_allowed_commerce_sales', 6, await scopeRead('crm_scope', 'commerce.sales')],
  ['ASSIGNMENT_ALLOWED_RECORDS_READ', 'crm_rd_assignment_allowed_records_read', 6, await scopeRead('crm_scope', 'records.read')],
  ['ASSIGNMENT_ALLOWED_RECORDS_WRITE', 'crm_rd_assignment_allowed_records_write', 6, await scopeRead('crm_scope', 'records.write')],
  ['ASSIGNMENT_ALLOWED_COMMERCE_APPROVE', 'crm_rd_assignment_allowed_commerce_approve', 6, await scopeRead('crm_scope', 'commerce.approve')],
  ['ASSIGNMENT_ALLOWED_PMS_READ', 'crm_rd_assignment_allowed_pms_read', 6, await scopeRead('crm_scope', 'pms.read')],
  ['REFERENCE_ALLOWED_COMMERCE_READ', 'crm_rd_reference_allowed_commerce_read', 6, await scopeRead('crm_reference', 'commerce.read')],
  ['REFERENCE_ALLOWED_RECORDS_READ', 'crm_rd_reference_allowed_records_read', 6, await scopeRead('crm_reference', 'records.read')],
  ['REFERENCE_ALLOWED_PMS_READ', 'crm_rd_reference_allowed_pms_read', 6, await scopeRead('crm_reference', 'pms.read')],
  ['MARKETING_CANDIDATE_EXISTS', 'crm_rd_marketing_candidate_exists', 5, crmOwnedSourceRowSql('1', crmMarketingCandidateSources, 'candidate', ' AND branch_id=? AND (?::text IS NULL OR department_id=?)')],
] as const);

describe('native CRM access-guard read registry', () => {
  it('registers every access kind with its exact Rust declaration and bind count', async () => {
    const registry = src('native_read_access_sql.rs');
    for (const [suffix, kind, binds] of await accessReads()) {
      expect(kind).toBe(`crm_rd_${suffix.toLowerCase()}`);
      expect(registry).toMatch(new RegExp(`pub const CRM_RD_${suffix}: &str\\s*=\\s*"${kind}";`));
      expect(registry).toMatch(new RegExp(`kind: CRM_RD_${suffix},\\s*sql: SQL_${suffix},\\s*bind_count: ${binds},`));
      expect(accessLiteral(suffix).split('?').length - 1).toBe(binds);
    }
  });

  it('keeps every retired access literal byte-identical to the TypeScript renderer', async () => {
    for (const [suffix, , , sql] of await accessReads()) expect(accessLiteral(suffix), suffix).toBe(sql);
  });

  it('hands the retired access guards to native reads', () => {
    const purchases = src('purchases.ts');
    const metric = src('metric-purchases.ts');
    const analytics = src('analytics-purchases.ts');
    expect(metric).toContain('crm_rd_metric_scope_allowed');
    expect(metric).not.toContain('CRM_RD_METRIC_SCOPE_ALLOWED');
    expect(metric).not.toContain('crmCurrentScopeAllowedSql');
    expect(analytics).toContain('crm_rd_analytics_current_commerce_read');
    expect(analytics).not.toContain('CRM_RD_ANALYTICS_CURRENT_COMMERCE_READ');
    const bridge = src('native-crm-read.ts');
    expect(bridge).not.toContain('CRM_RD_');
    expect(bridge).not.toContain('CRM_LOCK_');
    expect(analytics).not.toContain('crmCurrentScopeAllowedSql');
    expect(purchases).toContain('crm_rd_assignment_allowed_commerce_read');
    expect(purchases).toContain('crm_rd_reference_allowed_commerce_read');
    expect(purchases).toContain('crm_rd_marketing_candidate_exists');
    expect(purchases).not.toContain('crmAssignmentAllowedSql');
    expect(purchases).not.toContain('crmSourceExistsSql');
  });
});

/* ------------------------------------------------------------------------- *
 * Analytics owner-scope read family (owner options, events, overdue, qualify)
 * ------------------------------------------------------------------------- */

const analyticsRust = src('native_read_analytics_sql.rs');
const analyticsScopeMacro = analyticsRust.match(/macro_rules! crm_projection_scope \{\s*\(\) => \{\s*r#"([\s\S]*?)"#\s*\};\s*\}/)?.[1] ?? '';
const analyticsLegacyLiteral = (suffix: string) =>
  analyticsRust.match(new RegExp(`const SQL_ANALYTICS_${suffix}: &str = r#"([\\s\\S]*?)"#;`))?.[1] ?? '';
const analyticsScopedLiteral = (suffix: string) => {
  const match = analyticsRust.match(new RegExp(`const SQL_ANALYTICS_${suffix}_SCOPED: &str = concat!\\(\\s*r#"([\\s\\S]*?)"#,\\s*crm_projection_scope!\\(\\),\\s*r#"([\\s\\S]*?)"#,?\\s*\\);`));
  return match ? match[1] + analyticsScopeMacro + match[2] : '';
};
const HR_PEOPLE = 'SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people';
const ownerScopeSql = (where: string) =>
  crmDistinctOwnerSql(`l.owner_id id,COALESCE(person.legal_name,l.owner_id) name FROM crm_leads l LEFT JOIN (${HR_PEOPLE}) person ON person.user_id=l.owner_id AND person.company_id=l.company_id AND person.merged_into_id IS NULL WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND ${where} ORDER BY name`);
const eventScopeSql = (where: string) =>
  crmCaseEventLeadReadSql('event.lead_id,event.opportunity_id,event.action,event.snapshot_json,event.created_at', 'event.created_at<=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)', where, ' ORDER BY event.created_at,event.id');
const overdueScopeSql = (where: string) =>
  `SELECT activity.id,activity.lead_id FROM crm_lead_activities activity JOIN crm_leads l ON l.id=activity.lead_id AND l.company_id=activity.company_id WHERE activity.company_id=? AND activity.status='open' AND activity.due_date<? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR activity.owner_id=?) AND ${where}`;
const qualificationScopeSql = (where: string) =>
  crmCaseEventLeadReadSql('DISTINCT event.lead_id', "event.action='qualify' AND event.created_at<=?", where);

const analyticsReads = [
  ['OWNER_OPTIONS', 'crm_rd_analytics_owner_options', 'crm_rd_analytics_owner_options_scoped', 3, 6, ownerScopeSql],
  ['EVENTS', 'crm_rd_analytics_events', 'crm_rd_analytics_events_scoped', 6, 9, eventScopeSql],
  ['OVERDUE', 'crm_rd_analytics_overdue', 'crm_rd_analytics_overdue_scoped', 6, 9, overdueScopeSql],
  ['QUALIFICATION_EVENTS', 'crm_rd_analytics_qualification_events', 'crm_rd_analytics_qualification_events_scoped', 2, 5, qualificationScopeSql],
] as const;

describe('native CRM analytics scope read registry', () => {
  it('registers every analytics scope kind with its exact bind count', () => {
    for (const [suffix, kind, scopedKind, binds, scopedBinds] of analyticsReads) {
      expect(analyticsRust).toMatch(new RegExp(`pub const CRM_RD_ANALYTICS_${suffix}: &str\\s*=\\s*"${kind}";`));
      expect(analyticsRust).toMatch(new RegExp(`pub const CRM_RD_ANALYTICS_${suffix}_SCOPED: &str\\s*=\\s*"${scopedKind}";`));
      expect(analyticsRust).toMatch(new RegExp(`kind: CRM_RD_ANALYTICS_${suffix},\\s*sql: SQL_ANALYTICS_${suffix},\\s*bind_count: ${binds},`));
      expect(analyticsRust).toMatch(new RegExp(`kind: CRM_RD_ANALYTICS_${suffix}_SCOPED,\\s*sql: SQL_ANALYTICS_${suffix}_SCOPED,\\s*bind_count: ${scopedBinds},`));
      expect(analyticsLegacyLiteral(suffix).split('?').length - 1).toBe(binds);
      expect(analyticsScopedLiteral(suffix).split('?').length - 1).toBe(scopedBinds);
    }
    expect(analyticsRust).toContain('pub const READS: &[NativeReadStatement]');
  });

  it('keeps both closed scope variants byte-identical to the retired renderers', async () => {
    const actor = {
      companyId: 'company', branchId: 'branch', departmentId: 'department', assignmentId: 'assignment',
      userId: 'user', role: 'owner', permissions: ['commerce.read'], modules: ['crm'],
    } as never;
    const prevMode = process.env.ERPX_COMMERCE_PACKAGE_ENFORCEMENT, prevEnv = process.env.ERPX_ENVIRONMENT;
    process.env.ERPX_COMMERCE_PACKAGE_ENFORCEMENT = 'enforced'; process.env.ERPX_ENVIRONMENT = 'local';
    const crm = await crmLeadProjectionScope({} as never, actor);
    if (prevMode === undefined) delete process.env.ERPX_COMMERCE_PACKAGE_ENFORCEMENT; else process.env.ERPX_COMMERCE_PACKAGE_ENFORCEMENT = prevMode;
    if (prevEnv === undefined) delete process.env.ERPX_ENVIRONMENT; else process.env.ERPX_ENVIRONMENT = prevEnv;
    expect(crm.args).toEqual(['assignment', 'user', 'owner']);
    expect(analyticsScopeMacro.length).toBeGreaterThan(0);
    for (const [suffix, , , , , render] of analyticsReads) {
      expect(analyticsLegacyLiteral(suffix), suffix).toBe(render('TRUE'));
      expect(analyticsScopedLiteral(suffix), suffix).toBe(render(analyticsScopeMacro));
    }
  });

  it('routes the retired analytics reads through the closed variants', () => {
    const analytics = src('analytics.ts');
    expect(analytics).toContain('crm.args.length===0?\'crm_rd_analytics_owner_options\':\'crm_rd_analytics_owner_options_scoped\'');
    expect(analytics).toContain('crm.args.length===0?\'crm_rd_analytics_events\':\'crm_rd_analytics_events_scoped\'');
    expect(analytics).toContain('crm.args.length===0?\'crm_rd_analytics_overdue\':\'crm_rd_analytics_overdue_scoped\'');
    expect(analytics).toContain('crm.args.length===0?\'crm_rd_analytics_qualification_events\':\'crm_rd_analytics_qualification_events_scoped\'');
    expect(analytics).toContain('crm_rd_analytics_campaign_options_enforced');
    expect(analytics).toContain('crm_rd_analytics_revenue_scoped');
    expect(analytics).toContain('crm_rd_analytics_candidates_enforced');
    expect(analytics).toContain('crm_rd_analytics_touches_enforced_pms_denied');
    expect(analytics).toContain('crm_rd_analytics_costs_shadow');
    expect(analytics).toContain('crm_rd_analytics_base_rows_scoped');
    expect(analytics).not.toContain('crmClockedReadSql');
    expect(src('executive-metric-projections.ts')).toContain('crm_rd_analytics_metric_opportunity_pipeline_enforced');
    expect(src('executive-metric-projections.ts')).not.toContain('crmMetricBreakdownSql');
    expect(src('record-purchases.ts')).toContain('crm_rd_analytics_work_filter_sales_denied');
    expect(src('record-purchases.ts')).not.toContain('crmSalesOpportunitySql');
    expect(src('native-crm-sales-projection.ts')).toContain('/crm/sales-projection/opportunity-counts');
    expect(src('native-crm-sales-projection.ts')).not.toContain('crmSalesOpportunitySql');
    expect(analytics).not.toContain('crmCampaignOptionsSql');
    expect(analytics).not.toContain('crmRevenueJournalHeadSql');
    expect(analytics).not.toContain('crmScopedDescListSql');
    expect(analytics).not.toContain('crmDistinctOwnerSql');
    expect(analytics).not.toContain('crmCaseEventLeadReadSql');
    expect(analytics).not.toContain('peopleProjectionSources');
  });

  it('dispatches overdue-followups off the CRM gate helper, not the sales fragment source', () => {
    const metric = src('metric-purchases.ts');
    const projections = src('executive-metric-projections.ts');
    expect(metric).not.toContain('salesFollowupMetricSource');
    expect(metric).toContain('salesFollowupMetricHistoryAccess');
    expect(metric).toContain('export async function crmOverdueFollowupMetricSource');
    expect(metric).not.toContain('sql:""');
    expect(projections).toContain('crmOverdueFollowupMetricSource(sourceDb,a)');
    expect(projections).toContain('!overdue?.enforced');
    expect(projections).toContain('overdue?crmOverdueFollowupMetricSource(sourceDb,a):crmMetricSource(sourceDb,a,id)');
    for (const suffix of ['', '_MONTH', '_STATUS', '_BRANCH', '_DEPARTMENT']) {
      expect(analyticsRust).toMatch(new RegExp(`kind: CRM_RD_ANALYTICS_METRIC_OVERDUE_FOLLOWUPS${suffix},\\s*sql: SQL_ANALYTICS_METRIC_OVERDUE_FOLLOWUPS${suffix},\\s*bind_count: 7,`));
    }
    for (const suffix of ['_ENFORCED', '_ENFORCED_MONTH', '_ENFORCED_STATUS', '_ENFORCED_BRANCH', '_ENFORCED_DEPARTMENT']) {
      expect(analyticsRust).toMatch(new RegExp(`kind: CRM_RD_ANALYTICS_METRIC_OVERDUE_FOLLOWUPS${suffix},\\s*sql: SQL_ANALYTICS_METRIC_OVERDUE_FOLLOWUPS${suffix},\\s*bind_count: 11,`));
    }
  });

  it('leaves no audit residuals in the CRM adapters', () => {
    const findings = audit().filter(finding => finding.path.startsWith('modules/crm/'));
    expect(findings).toHaveLength(0);
    const counts = Object.fromEntries([...new Set(findings.map(finding => finding.path))].sort().map(path => [
      path.replace('modules/crm/server/src/adapters/', ''),
      findings.filter(finding => finding.path === path).length,
    ]));
    expect(counts).toEqual({});
    for (const finding of findings) {
      expect(finding.snippet).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/i);
    }
  }, 180_000);
});
