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
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

/** fam7 (R8W281): the r35 assignment-module EXISTS wrapper folded into the
 * canonical r46 select-body renderer at its sole production caller
 * (purchases.ts). This local fold is the retired helper's exact composition;
 * hashes pin the pre-fold bytes captured at base 14fdb94a39. */
const assignmentExists = (alias: string, suffix: string) => {
  const q = alias ? `${alias}.` : '';
  return `EXISTS(${crmSelectBodySql(`1 FROM assignments${alias ? ` ${alias}` : ''} WHERE ${q}id=? AND (jsonb_array_length(${q}modules_json::jsonb)=0 OR ${q}modules_json::jsonb @> jsonb_build_array(${suffix}`)}`;
};
const BUYER = 'export const crmAssignmentModuleExists=`EXISTS(${crmSelectBodySql(`1 FROM assignments selected WHERE';

const retired: Array<[string, string, string, string]> = [
  ['metric bare assignment EXISTS',
    ' AND ' + assignmentExists('', `'crm'::text)))`),
    " AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('crm'::text)))",
    'e40ce21ae0b843282925012d0fa1a44bcb64b11d2a35703fe07ee4c4b484bccf'],
  ['aliased assignment prefix',
    assignmentExists('selected', ''),
    'EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(',
    '04efd651529e20ada41261ff60f4d06f614f5d1b02b08f5ec5e8bab1a4ce65eb'],
];

describe('crm read-tail r35 byte-identical read heads', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect(rendered).toContain('SELECT ');
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test.each(retired)('%s keeps its pre-fold hash', (_name, rendered, _expected, hash) => {
    expect(sha(rendered)).toBe(hash);
  });

  test('wrapper file is gone and the sole caller composes the canonical renderer', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r35-sql.ts'))).toBe(false);
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain('crmAssignmentModuleExistsSql');
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain('read-tail-r35-sql');
    }

    const identities = src('identities.ts');
    // The account, contact and guest-link identity reads are native owner
    // reads; the TS renderer remains the byte-parity authority only.
    expect(identities.match(/crmContactAccountReadSql\(/g) ?? []).toHaveLength(0);
    expect(identities).not.toContain("crmContactAccountReadSql('c.id,c.account_id,c.name,c.detail,c.version','a',");
    expect(identities).not.toContain("crmContactAccountReadSql('c.id,c.name,c.account_id','acc',");
    expect(identities).toContain('crm_rd_identity_accounts');
    expect(identities).toContain('crm_rd_identity_contacts');
    expect(identities).toContain('crm_rd_identity_guest_links');
    expect(identities).not.toContain('SELECT c.id,c.account_id,c.name,c.detail,c.version FROM crm_contacts');
    expect(identities).not.toContain('SELECT c.id,c.name,c.account_id FROM crm_contacts');
    const native = src('guest_history_postgres.rs');
    expect(native).toContain('SELECT c.id,c.name,c.account_id FROM crm_contacts c ');
    expect(native).toContain('WHERE c.id=$1 AND c.company_id=$2');

    const purchases = src('purchases.ts');
    expect(purchases).toContain(BUYER);
    expect(src('metric-purchases.ts')).toContain('crm_rd_metric_scope_allowed');
    expect(src('metric-purchases.ts')).not.toContain('EXISTS(SELECT 1 FROM assignments WHERE id=?');
  });

  test('keeps bind order unchanged at every retained site', () => {
    const identities = src('identities.ts'), metric = src('metric-purchases.ts'), purchases = src('purchases.ts');
    expect(identities).toContain('filtered?\'crm_rd_identity_accounts_filtered\':\'crm_rd_identity_accounts\',[a.companyId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(identities).toContain('filtered?\'crm_rd_identity_contacts_filtered\':\'crm_rd_identity_contacts\',[a.companyId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(identities).toContain('filtered?\'crm_rd_identity_guest_links_filtered\':\'crm_rd_identity_guest_links\',[a.companyId,a.branchId,a.branchId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId]');
    expect(identities).not.toContain('.bind(contactId,a.companyId');
    expect(metric).toContain('[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.companyId,actor.branchId,actor.departmentId],database)');
    expect(metric).not.toContain('crmAssignmentModuleExists');
    expect(metric).toContain('return {sql:"",args:[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]};');
    expect(src('analytics-purchases.ts')).toContain('crm_rd_analytics_current_records_marketing');
    expect(purchases).toContain(BUYER);
  });

  test('leaves locks, command receipts, native kinds and r8-r34 helpers untouched', () => {
    const purchases = src('purchases.ts'), analytics = src('analytics-purchases.ts');
    expect(purchases).toContain('crm_lock_purchase_sources');
    expect(purchases).toContain('crm_rd_command_receipt_exists');
    expect(analytics).toContain('crm_rd_analytics_current_commerce_read');
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).toContain(kind);
    for (const [file, token] of [
      ['purchases.ts', "crmSelectBodySql('account.id,account.company_id,NULL::text branch_id,NULL::text department_id,')"],
      ['record-purchases.ts', '`EXISTS(WITH crm_clock${crmClockCteSql} ${crmSelectBodySql(`1 FROM (${recordRows}) crm_source CROSS JOIN crm_clock'],
    ] as const) expect(src(file)).toContain(token);
  });

  test.each([
    ['', `'crm'::text)))`],
    ['selected', ''],
    ['scope', '?::text)))'],
  ])('the EXISTS head folds into the owner select-one plan for alias %#', (alias, suffix) => {
    const q = alias ? `${alias}.` : '';
    const body = `assignments${alias ? ` ${alias}` : ''} WHERE ${q}id=? AND (jsonb_array_length(${q}modules_json::jsonb)=0 OR ${q}modules_json::jsonb @> jsonb_build_array(${suffix}`;
    expect(assignmentExists(alias, suffix)).toBe(`EXISTS(${crmSelectBodySql(`1 FROM ${body}`)}`);
    expect(assignmentExists(alias, suffix)).toBe(`EXISTS(SELECT 1 FROM ${body}`);
  });

  test('retirement:ts-statements folds the assignment EXISTS head (39 -> 38)', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThan(39);
    expect(src('native_read_sql.rs')).toContain('assignment_module_exists_head_is_the_owner_select_one_plan');
  });
});
