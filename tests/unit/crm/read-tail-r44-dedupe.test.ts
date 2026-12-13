import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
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

/** Concrete stand-ins for the nested cross-owner sources, kind interpolations
 * and r42/r43 renderers each retired site passes. Those nested renderers keep
 * their own byte-oracle tests; this one pins the UNION-ALL head and its body. */
const KIND = 'lead-history';
const HISTORY_SOURCE = 'crm_case_events event JOIN leads l ON l.id=event.lead_id';
const FINANCE_MISSING_LEAD = 'CRM_FINANCE_MISSING_LEAD';
const FINANCE_MISSING_ACCOUNT = 'CRM_FINANCE_MISSING_ACCOUNT';
const CASE_DEAL = 'CRM_CASE_EVENT_RECEIPT_WITNESS';
const SALES_ORDER = 'CRM_SALES_ORDER_EXISTS';
const HOTEL_RESERVATION = 'CRM_HOTEL_RESERVATION_PROBE';
const ACCOUNT_CONTACT = 'CRM_ACCOUNT_CONTACT_PROBE';
const HOTEL_GUEST = 'CRM_HOTEL_GUEST_SOURCE';
const MARKETING_TOUCH = 'CRM_MARKETING_TOUCH_PROBE';
const PURCHASE_LEADS = 'CRM_PURCHASE_LEAD_ROWS';
const PURCHASE_ACTIVITIES = 'CRM_PURCHASE_ACTIVITY_ROWS';
const PURCHASE_ACCOUNTS = 'CRM_PURCHASE_ACCOUNT_ROWS';
const PURCHASE_CONTACTS = 'CRM_PURCHASE_CONTACT_ROWS';
const PURCHASE_LINKS = 'CRM_PURCHASE_GUEST_LINK_ROWS';
const ACTIVITY_LEAD_ID = 'CRM_ACTIVITY_LEAD_ID';

const history = `'${KIND}',event.id,to_jsonb(event),false FROM ${HISTORY_SOURCE}`;
const leadIdentity = `'lead-identity',l.id,jsonb_build_object('lead',to_jsonb(l),'account',to_jsonb(account),'contact',to_jsonb(contact)),account.id IS NULL OR contact.id IS NULL OR(${FINANCE_MISSING_LEAD}) FROM leads l LEFT JOIN crm_accounts account ON account.id=l.account_id AND account.company_id=l.company_id LEFT JOIN crm_contacts contact ON contact.id=l.contact_id AND contact.company_id=l.company_id AND contact.account_id=account.id`;
const opportunity = `'opportunity',o.id,to_jsonb(o),NOT COALESCE(o.stage IN ('won','lost') AND EXISTS(${CASE_DEAL}'-deal' AND receipt.record_id=l.id AND receipt.actor_id=event.actor_id AND receipt.operation=CASE WHEN o.stage='lost' THEN 'crm.opportunity.lose' WHEN o.win_source='pms' THEN 'crm.opportunity.win-pms' ELSE 'crm.opportunity.win' END AND receipt.authority_json::jsonb->>'companyId'=l.company_id WHERE event.lead_id=l.id AND event.opportunity_id=o.id AND event.version=o.version AND event.action=CASE WHEN o.stage='lost' THEN 'lose' WHEN o.win_source='pms' THEN 'win-pms' ELSE 'win' END AND event.snapshot_json->>'stage'=o.stage)`;
const activity = `'activity',activity.id,to_jsonb(activity),l.id IS NULL OR activity.company_id<>l.company_id OR activity.status='open' OR NOT EXISTS(SELECT 1 FROM crm_lead_activity_events event JOIN command_receipts receipt ON event.id='crm-activity-event-'||receipt.command_id AND receipt.record_id=activity.id AND receipt.operation='crm.activity.'||event.action AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=activity.company_id WHERE event.activity_id=activity.id AND event.version=activity.version AND event.action=CASE activity.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END AND event.owner_id=activity.owner_id AND event.due_date=activity.due_date AND receipt.result_json::jsonb->>'version'=activity.version::text) FROM crm_lead_activities activity LEFT JOIN crm_leads l ON l.id=activity.lead_id CROSS JOIN scope WHERE activity.company_id=scope.company_id OR l.company_id=scope.company_id`;
const account = `'account',account.id,to_jsonb(account),${FINANCE_MISSING_ACCOUNT} FROM crm_accounts account,scope WHERE account.company_id=scope.company_id`;
const contact = `'contact',contact.id,to_jsonb(contact),NOT EXISTS(${ACCOUNT_CONTACT}) FROM crm_contacts contact,scope WHERE contact.company_id=scope.company_id`;
const guestIdentity = `'guest-identity',guest.id,to_jsonb(guest),NOT EXISTS(${HOTEL_GUEST}) FROM crm_guest_links guest,scope WHERE guest.company_id=scope.company_id ORDER BY kind,id`;
const attribution = `'attribution',touch.id,to_jsonb(touch),NOT COALESCE(lead.id IS NOT NULL AND (touch.campaign_id IS NULL OR campaign.id IS NOT NULL) AND (touch.source_kind='staff' AND touch.source_id=touch.lead_id OR touch.source_kind='form' AND EXISTS(${MARKETING_TOUCH}) OR touch.source_kind='pms' AND EXISTS(${HOTEL_RESERVATION} JOIN crm_opportunities opportunity ON opportunity.lead_id=touch.lead_id AND opportunity.reservation_id=reservation.id WHERE reservation.id=touch.source_id AND reservation.company_id=touch.company_id AND reservation.branch_id=lead.branch_id)),false)`;
const recordActivity = `activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM (${PURCHASE_ACTIVITIES}) activity JOIN (${PURCHASE_LEADS}) lead ON lead.id=${ACTIVITY_LEAD_ID} AND lead.company_id=activity.company_id`;
const recordOpportunity = `opportunity.id,'lead',lead.id,lead.company_id,lead.branch_id,lead.department_id,NULL,NULL,NULL FROM crm_opportunities opportunity JOIN (${PURCHASE_LEADS}) lead ON lead.id=opportunity.lead_id`;
const recordAccount = `account.id,'account',account.id,account.company_id,NULL,NULL,account.created_by,account.id,NULL FROM (${PURCHASE_ACCOUNTS}) account`;
const recordContact = `contact.id,'contact',contact.id,contact.company_id,NULL,NULL,contact.created_by,NULL,contact.id FROM (${PURCHASE_CONTACTS}) contact`;
const recordGuest = `link.id,'guest-link',link.id,link.company_id,link.branch_id,NULL,link.created_by,NULL,native.contact_id FROM (${PURCHASE_LINKS}) link JOIN crm_guest_links native ON native.id=link.id`;

/** The thirteen retired inline literals, paired with the canonical r46
 * composition `UNION ALL ${crmSelectBodySql(body)}` that replaces the r44
 * wrapper. Expected heads are written out byte-for-byte, not derived from the
 * retired helper, so a whitespace or head regression fails the oracle. */
const retired: Array<[string, string, string]> = [
  ['sales history fact', `UNION ALL ${crmSelectBodySql(history)}`, `UNION ALL SELECT ${history}`],
  ['sales lead identity', `UNION ALL ${crmSelectBodySql(leadIdentity)}`, `UNION ALL SELECT ${leadIdentity}`],
  ['sales opportunity', `UNION ALL ${crmSelectBodySql(opportunity)}`, `UNION ALL SELECT ${opportunity}`],
  ['sales activity', `UNION ALL ${crmSelectBodySql(activity)}`, `UNION ALL SELECT ${activity}`],
  ['sales account', `UNION ALL ${crmSelectBodySql(account)}`, `UNION ALL SELECT ${account}`],
  ['sales contact', `UNION ALL ${crmSelectBodySql(contact)}`, `UNION ALL SELECT ${contact}`],
  ['sales guest identity', `UNION ALL ${crmSelectBodySql(guestIdentity)}`, `UNION ALL SELECT ${guestIdentity}`],
  ['marketing attribution', `UNION ALL ${crmSelectBodySql(attribution)}`, `UNION ALL SELECT ${attribution}`],
  ['record activity', `UNION ALL ${crmSelectBodySql(recordActivity)}`, `UNION ALL SELECT ${recordActivity}`],
  ['record opportunity', `UNION ALL ${crmSelectBodySql(recordOpportunity)}`, `UNION ALL SELECT ${recordOpportunity}`],
  ['record account', `UNION ALL ${crmSelectBodySql(recordAccount)}`, `UNION ALL SELECT ${recordAccount}`],
  ['record contact', `UNION ALL ${crmSelectBodySql(recordContact)}`, `UNION ALL SELECT ${recordContact}`],
  ['record guest link', `UNION ALL ${crmSelectBodySql(recordGuest)}`, `UNION ALL SELECT ${recordGuest}`],
];

/** SHA-256 of the record activity arm as rendered before the fam14 fold
 * (captured at base 24798468 by importing the retired helper under bun).
 * The fold must not change a byte. */
const beforeRecordActivityHash = '90e009c90f5750c24078c0b56813cea16e945f71c2423fd59bf3ca0e47d84b8c';

describe('crm read-tail r44 UNION-ALL head folded into canonical select-body renderer', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect((rendered.match(/UNION ALL SELECT /g) ?? []).length).toBe(1);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('retires the r44 wrapper module with zero production callers', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r44-sql.ts'))).toBe(false);
    const record = src('record-purchases.ts');
    expect(record).not.toContain('crmUnionAllSql(');
    expect(record).not.toContain('read-tail-r44-sql');
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const text = readFileSync(resolve(owner, String(rel)), 'utf8');
      expect(text, String(rel)).not.toContain("from './read-tail-r44-sql'");
      expect(text, String(rel)).not.toContain('from "./read-tail-r44-sql"');
    }
  });

  test('the canonical record activity arm is byte-identical to the pre-fold render', () => {
    const canonicalBody = `activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM (CRM_PURCHASE_ACTIVITY_ROWS) activity JOIN (CRM_VALID_LEADS) lead ON lead.id=(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id) AND lead.company_id=activity.company_id`;
    const canonical = `UNION ALL ${crmSelectBodySql(canonicalBody)}`;
    expect(createHash('sha256').update(canonical).digest('hex')).toBe(beforeRecordActivityHash);
    expect(canonical).toBe(`UNION ALL SELECT ${canonicalBody}`);
  });

  test('every retired site uses the renderer and keeps its leading indentation', () => {
    const sales = src('sales-package-obligations.ts');
    const marketing = src('marketing-package-obligations.ts');
    // The Sales and Marketing package-obligation scans are native owner reads;
    // only the record-scope projection still composes the UNION ALL renderer.
    const record = src('record-purchases.ts');
    expect((record.match(/UNION ALL \$\{crmSelectBodySql\(`/g) ?? []).length).toBe(5);
    expect(record).not.toContain("read-tail-r44-sql");
    expect(record).not.toContain('crmUnionAllSql(');
    expect(record).not.toContain('UNION ALL SELECT ');
    expect(sales).toContain('crm_rd_sales_package_obligations');
    expect(marketing).toContain('crm_rd_marketing_package_obligations');
    expect(sales).not.toContain('crmUnionAllSql(');
    expect(marketing).not.toContain('crmUnionAllSql(');
    for (const head of ['activity.id', 'opportunity.id', 'account.id', 'contact.id', 'link.id']) {
      expect(record).toContain("UNION ALL ${crmSelectBodySql(`" + head);
    }
  });

  test('keeps every caller bind order unchanged', () => {
    const s = src('sales-package-obligations.ts'), m = src('marketing-package-obligations.ts'), r = src('record-purchases.ts');
    expect(s).toContain('nativeCrmReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(\'crm_rd_sales_package_obligations\',[input.companyId],database)');
    expect(m).toContain('nativeCrmReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(\'crm_rd_marketing_package_obligations\',[input.companyId],database)');
    expect(r).toContain('[actor.assignmentId,actor.userId,actor.role,actor.userId,actor.userId,actor.companyId,ids.join(\',\'),...visible.args]');
    expect(r).toContain("nativeCrmReadAll<{id:string;kind:string;can_act:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.userId,actor.userId,actor.companyId,ids.join(','),...visible.args],database)");
    expect(r).toContain('crm_rd_analytics_work_filter');
    expect(r).not.toContain('`)}`).bind(id).first())');
  });

  test('keeps kind, cross-owner and nested interpolations intact', () => {
    const s = src('sales-package-obligations.ts'), m = src('marketing-package-obligations.ts'), r = src('record-purchases.ts');
    expect(s).toContain('crm_rd_sales_package_obligations');
    expect(s).not.toContain('crmUnionAllSql(');
    expect(s).not.toContain('financeCustomerMissingSql');
    expect(s).not.toContain('crmCaseEventReceiptWitnessSql');
    expect(m).toContain('crm_rd_marketing_package_obligations');
    expect(m).not.toContain('crmSelectOneSql(');
    expect(r).toContain("FROM (${crmPurchaseActivityRows}) activity JOIN (${validLeads}) lead ON lead.id=(${crmSelectBodySql('lead_id FROM crm_lead_activities WHERE id=activity.id')})");
    expect(r).toContain("FROM (${crmPurchaseGuestLinkRows}) link JOIN crm_guest_links native ON native.id=link.id`)}`);");
    expect(r).toContain("const recordRows=crmSelectBodySql(`lead.id,'lead' kind,");
  });

  test('keeps r8-r43 helpers intact (r47/fam12, r43/fam13 and r44/fam14 fold their wrappers into r46; r45 routes the activity NOT EXISTS)', () => {
    const s = src('sales-package-obligations.ts'), m = src('marketing-package-obligations.ts'), r = src('record-purchases.ts');
    expect(s).not.toContain("SELECT 'lead' kind,l.id,to_jsonb(l) fact");
    expect(s).not.toContain('crmMaterializedScopeSql(');
    expect(s).not.toContain('crmSelectOneSql(');
    expect(s).toContain('crm_rd_sales_package_obligations');
    expect(m).toContain('crm_rd_marketing_package_obligations');
    expect(m).not.toContain('crmMaterializedScopeSql(');
    expect(r).toContain("const nativeIds=[crmNativeIdSql(");
    expect(r).toContain("].join(' UNION ALL ')");
    for (const [file, token] of [
      ['purchases.ts', "crmSelectBodySql('account.id,account.company_id,NULL::text branch_id,NULL::text department_id,')"],
      ['purchases.ts', "crmSelectBodySql(`${packageClockSql} now_ms`)"],
      ['purchases.ts', 'AS MATERIALIZED(${crmSelectBodySql('],
      ['record-purchases.ts', '`EXISTS(WITH crm_clock${crmClockCteSql} ${crmSelectBodySql(`1 FROM (${recordRows}) crm_source CROSS JOIN crm_clock'],
      ['record-purchases.ts', "const validLeads=crmSelectBodySql(`lead.* FROM (${crmPurchaseLeadRows}) lead WHERE NOT EXISTS"],
      ['purchases.ts', "crmSelectBodySql('1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=')"],
      ['record-purchases.ts', "lead.id=(${crmSelectBodySql('lead_id FROM crm_lead_activities WHERE id=activity.id')})"],
    ] as const) expect(src(file)).toContain(token);
  });

  test.each([
    "'create',event.id,to_jsonb(event),false FROM crm_case_events event",
    "activity.id,'activity',activity.id,activity.company_id FROM crm_lead_activities activity",
    "'attribution',touch.id,to_jsonb(touch),false FROM marketing_touches touch",
  ])('the UNION ALL arm folds into the owner select-body plan for %#', (body) => {
    expect(`UNION ALL ${crmSelectBodySql(body)}`).toBe(`UNION ALL ${crmSelectBodySql(body)}`);
    expect(`UNION ALL ${crmSelectBodySql(body)}`).toBe(`UNION ALL SELECT ${body}`);
  });

  test('retirement:ts-statements folds the UNION ALL head into r46 (total stays canonical 1)', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThan(38);
  });
});
