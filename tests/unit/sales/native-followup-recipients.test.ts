import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { commercialOwnerProjectionSources as commerce } from '@erpx/commerce-server/public/commercial-owner-projection-sources';
import { commercialOwnerProjectionSources as identity } from '@erpx/identity-access-server/public/commercial-owner-projection-sources';
import { commercialOwnerProjectionSources as payroll } from '@erpx/people-payroll-server/public/commercial-owner-projection-sources';

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const source = read('native_sales_read_sql.rs');
const followups = read('followups.ts');
const transport = read('native-sales-read.ts');
const obligations = read('package-obligations.ts');

const scope = 'o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)';
// Lane 264: prod salesRecipientEligibility retired; test-local copy is the
// byte oracle for the Rust recipients statement (default 'o'/'c.owner_id').
const recipientEligibility = `EXISTS(SELECT 1 FROM (${identity.assignments}) a JOIN (${payroll.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${payroll.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`;

/** The exact pre-cut rendered TypeScript statement, recomputed from owner-local
 * projections. No bind, alias, permission or column may drift under the cut. */
const rendered = `SELECT DISTINCT c.owner_id id,p.legal_name name FROM (SELECT DISTINCT user_id owner_id FROM (${identity.assignments}) assignments WHERE company_id=?) c JOIN (${payroll.hr_people}) p ON p.user_id=c.owner_id AND p.company_id=? JOIN (${commerce.commerce_orders}) o ON o.id=? WHERE ${scope} AND ${recipientEligibility} AND (p.legal_name,c.owner_id)>(?,?) ORDER BY p.legal_name,c.owner_id LIMIT ?`;

describe('native Sales followup recipients read', () => {
  test('Rust registry owns the byte-identical retired statement', () => {
    expect(rendered).toHaveLength(2829);
    expect((rendered.match(/\?/g) ?? []).length).toBe(11);
    expect(createHash('sha256').update(rendered).digest('hex')).toBe(
      'cd6867469efd7f40def8cd1c4760c25b18301feb3676150ca775996ce252d781',
    );
    const escaped = rendered.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
    expect(source).toContain(`pub const RD_FOLLOWUP_RECIPIENTS: &str = "sales_rd_followup_recipients";`);
    expect(source).toContain(`"${escaped}"`);
    expect(source).toContain('bind_count: 11,');
    expect(source.match(/READ_FOLLOWUP_RECIPIENTS,/g) ?? []).toHaveLength(1); // registry entry
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(rendered.toUpperCase()).not.toContain(word);
  });

  test('TS adapter transports bounded identities with no SQL mirror', () => {
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_RECIPIENTS');
    expect(followups).toContain("nativeSalesReadRows<{id:string;name:string}>('sales_rd_followup_recipients',[...binds,name,owner,500])");
    expect(followups).not.toContain('SELECT DISTINCT c.owner_id');
    expect(followups).not.toContain('identity_accessProjectionSources');
    expect(followups).not.toContain('people_payrollProjectionSources');
    expect(followups).toContain("nativeSalesReadRows<Row>('sales_rd_followup_events',[id,guard,version,500])");
  });

  test('r7-r17 generators and source locks stay untouched', () => {
    for (const literal of [
      'const orderDeliveryExistsSql=',
      'const commandAuditPrefixSql=',
      'const factKind=',
      'const scopedSource=',
      'const ecommerceOrderScope=',
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows=');
    expect(read('followup-purchases.ts')).not.toContain('const followupExists=');
    expect(read('followup-purchases.ts').match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });
});
