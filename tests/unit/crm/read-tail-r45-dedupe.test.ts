import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmHotelReservationSources } from '@erpx/pms-server/public/crm-purchase-sources';
import { crmPurchaseOpportunityRows } from '../../../modules/crm/server/src/adapters/purchases';
import { crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';
const crmSelectOneSql = (body: string) => crmSelectBodySql(`1 FROM ${body}`);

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

/** The four owner-local probes and the SQL they rendered at the r44 AFTER=61
 *  baseline. Expected strings are written out, not derived from the helper, so
 *  a head, trailing-tail or whitespace regression fails the byte oracle. */
const retired = [
  {
    name: 'purchases guest-link EXISTS',
    file: 'purchases.ts',
    prefix: ' AND EXISTS(${crmSelectBodySql(`1 FROM ',
    body: 'crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id',
    sql: 'SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id',
    rendered: 'EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)',
    old: 'EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=',
  },
  {
    name: 'sales lead-activity NOT EXISTS',
    file: 'sales-package-obligations.ts',
    prefix: 'OR NOT EXISTS(${crmSelectBodySql(`1 FROM ',
    body: `crm_lead_activity_events event JOIN command_receipts receipt ON event.id='crm-activity-event-'||receipt.command_id AND receipt.record_id=activity.id AND receipt.operation='crm.activity.'||event.action AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=activity.company_id WHERE event.activity_id=activity.id AND event.version=activity.version AND event.action=CASE activity.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END AND event.owner_id=activity.owner_id AND event.due_date=activity.due_date AND receipt.result_json::jsonb->>'version'=activity.version::text`,
    sql: `SELECT 1 FROM crm_lead_activity_events event JOIN command_receipts receipt ON event.id='crm-activity-event-'||receipt.command_id AND receipt.record_id=activity.id AND receipt.operation='crm.activity.'||event.action AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=activity.company_id WHERE event.activity_id=activity.id AND event.version=activity.version AND event.action=CASE activity.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END AND event.owner_id=activity.owner_id AND event.due_date=activity.due_date AND receipt.result_json::jsonb->>'version'=activity.version::text`,
    rendered: `NOT EXISTS(SELECT 1 FROM crm_lead_activity_events event JOIN command_receipts receipt ON event.id='crm-activity-event-'||receipt.command_id AND receipt.record_id=activity.id AND receipt.operation='crm.activity.'||event.action AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=activity.company_id WHERE event.activity_id=activity.id AND event.version=activity.version AND event.action=CASE activity.status WHEN 'completed' THEN 'complete' WHEN 'cancelled' THEN 'cancel' END AND event.owner_id=activity.owner_id AND event.due_date=activity.due_date AND receipt.result_json::jsonb->>'version'=activity.version::text)`,
    old: 'NOT EXISTS(SELECT 1 FROM crm_lead_activity_events event JOIN command_receipts receipt ON',
  },
] as const;

const site = (name: string) => {
  const found = retired.find(value => value.name === name);
  if (!found) throw Error(`missing oracle: ${name}`);
  return found;
};

/** Body between a unique call prefix and the closing backtick of its argument. */
const bodyAt = (text: string, prefix: string) => {
  const i = text.indexOf(prefix);
  if (i < 0) throw Error(`missing call prefix: ${prefix}`);
  const start = i + prefix.length;
  const end = text.indexOf('`)', start);
  if (end < 0) throw Error('missing call close');
  return text.slice(start, end);
};

describe('crm read-tail r45 byte-identical SELECT 1 probe reuse', () => {
  test.each(retired)('$name reproduces its r44 BEFORE literal byte-for-byte', ({ body, sql, rendered }) => {
    expect(crmSelectOneSql(body)).toBe(sql);
    const wrapper = rendered.match(/^(NOT )?EXISTS\(/)?.[0] ?? '';
    expect(rendered).toBe(wrapper + sql + (wrapper ? ')' : ''));
    expect((rendered.match(/SELECT /g) ?? []).length).toBe(1);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('retires the r42 wrapper into the canonical r46 renderer', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r42-sql.ts'))).toBe(false);
    const helper = src('read-tail-r46-sql.ts');
    expect((helper.match(/crmSelectBodySql =/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(1);
  });

  test('each source body is verbatim and its inline literal is retired', () => {
    for (const { file, prefix, body, rendered, old } of retired) {
      const text = src(file);
      // The Sales package-obligation scan is a native owner read now; the
      // remaining purchase probes stay byte-identical TS renderers.
      if (file === 'sales-package-obligations.ts') {
        expect(text).toContain('crm_rd_sales_package_obligations');
        expect(text).not.toContain('crmSelectOneSql(');
        continue;
      }
      expect(bodyAt(text, prefix)).toBe(body);
      expect(text).toContain(prefix + body + '`)');
      expect(text).not.toContain(old);
      expect(text).not.toContain(rendered.replace(/^(NOT )?EXISTS\(/, '').replace(/\)$/, ''));
    }
  });

  test('exported probes render through the helper at runtime', () => {
    const guest = site('purchases guest-link EXISTS');
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmHotelReservationProbeSql');
    expect(purchases).not.toContain('crmCaseEventReceiptWitnessSql');
    expect(crmPurchaseOpportunityRows.match(/EXISTS\(SELECT 1 FROM crm_guest_links guest_link[^)]*\)/)?.[0]).toBe(guest.rendered);
  });

  test('keeps caller tails, the trailing || and every bind order verbatim', () => {
    const sales = src('sales-package-obligations.ts');
    expect(sales).toContain('crm_rd_sales_package_obligations');
    expect(sales).not.toContain('crmCaseEventReceiptWitnessSql');
    expect(sales).not.toContain('crmHotelReservationProbeSql');
    expect(src('marketing-package-obligations.ts')).toContain('crm_rd_marketing_package_obligations');
    expect(sales).toContain('nativeCrmReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(\'crm_rd_sales_package_obligations\',[input.companyId],database)');
    expect(src('purchases.ts')).not.toContain('(kind===\'lead\'?` AND (NOT EXISTS(${crmSelectBodySql(`1 FROM ');
    expect(src('purchases.ts')).toContain('crm_rd_purchase_opportunity_exists');
  });

  test('leaves the no-space attachment probe and direct command-receipt reads untouched', () => {
    expect(src('attachment-read.ts')).toContain('nativeCrmReadFirst(currentKind,[actor.companyId,actor.branchId,actor.departmentId,...current.args],database)');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
  });

  test('reuses the one renderer at every retained call site', () => {
    expect((src('purchases.ts').match(/crmSelectBodySql\(`1 FROM |crmSelectBodySql\('1 FROM /g) ?? []).length).toBe(4);
    expect((src('sales-package-obligations.ts').match(/crmSelectOneSql\(/g) ?? []).length).toBe(0);
    expect(src('sales-package-obligations.ts')).toContain('crm_rd_sales_package_obligations');
  });

  test('retirement:ts-statements drops from the r44 AFTER=61 to 57', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThan(61);
  });
});
