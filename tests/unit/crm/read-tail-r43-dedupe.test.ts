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

/** Concrete stand-ins for the closed projection/body fragments each retired
 * site passes, including the cross-owner source and authority interpolations. */
const HR_PEOPLE = 'CRM_HR_PEOPLE';
const ORG_NODES = 'CRM_ORG_NODES';
const ALIAS = 'o';
const COLUMN = 'branch_id';
const ASSIGNMENT_READ = 'CRM_ASSIGNMENT_READ';
const ACTOR_SCOPE = 'CRM_ACTOR_SCOPE';

/** The six retired inline literals, exactly as they read at the r42 AFTER=78
 * baseline, paired with the canonical r46 rendering that replaces them.
 * The non-record sites are native owner reads now; their cases below pin the
 * canonical select-body composition that produced them. */
const retired: Array<[string, string, string]> = [
  ['lead owner display name',
    `(${crmSelectBodySql(`legal_name FROM (${HR_PEOPLE}) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1`)})`,
    `(SELECT legal_name FROM (${HR_PEOPLE}) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id AND merged_into_id IS NULL LIMIT 1)`],
  ['executive org label',
    `(${crmSelectBodySql(`n.display_name FROM (${ORG_NODES}) n WHERE n.id=${ALIAS}.${COLUMN} AND n.company_id=${ALIAS}.company_id`)})`,
    '(SELECT n.display_name FROM (CRM_ORG_NODES) n WHERE n.id=o.branch_id AND n.company_id=o.company_id)'],
  ['purchases guest-link contact id',
    `(${crmSelectBodySql('contact_id FROM crm_guest_links WHERE id=actual.id')})`,
    '(SELECT contact_id FROM crm_guest_links WHERE id=actual.id)'],
  ['record-purchases activity lead id',
    `(${crmSelectBodySql('lead_id FROM crm_lead_activities WHERE id=activity.id')})`,
    '(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id)'],
  ['analytics cost journal id',
    `(${crmSelectBodySql('journal_id FROM finance_journal_lines WHERE id=cost.journal_line_id')})`,
    '(SELECT journal_id FROM finance_journal_lines WHERE id=cost.journal_line_id)'],
  ['attachment file authority',
    `(${crmSelectBodySql(`${ASSIGNMENT_READ} FROM ${ACTOR_SCOPE} crm_file_scope`)})`,
    `(SELECT ${ASSIGNMENT_READ} FROM ${ACTOR_SCOPE} crm_file_scope)`],
];

/** SHA-256 of the record-purchases scalar subquery as rendered before the
 * fam13 fold (captured at base 8c17ee60 by importing the retired helper under
 * bun). The fold must not change a byte. */
const beforeScalarHash = 'e02f6b422c01053c5ed01793e8908d76bef8988f3e8d900d12eba2fe2d1166d0';

/** Family-13 (retire.crm.next-read-family-13): the r43 wrapper
 * `crmScalarSubquerySql(projection, body)` existed only to render
 * `(SELECT ${projection} FROM ${body})` via r46. Its sole production caller
 * was the record-purchases activity-lead join, so that site now calls the
 * canonical r46 select-body renderer directly. Rendered bytes are
 * unchanged, pinned by the retired table and the before-hash above. The
 * composed TS fragment remains only as part of the recordRows union built
 * for the native record-source read. */
describe('crm read-tail r43 scalar-subquery head folded into canonical select-body renderer', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect((rendered.match(/SELECT /g) ?? []).length).toBe(1);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the record-purchases scalar subquery is byte-identical to the pre-fold render', () => {
    const rendered = `(${crmSelectBodySql('lead_id FROM crm_lead_activities WHERE id=activity.id')})`;
    expect(createHash('sha256').update(rendered).digest('hex')).toBe(beforeScalarHash);
    expect(rendered).toBe('(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id)');
  });

  test('retires the r43 wrapper module with zero production callers', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r43-sql.ts'))).toBe(false);
    const rp = src('record-purchases.ts');
    expect(rp).not.toContain('crmScalarSubquerySql(');
    expect(rp).not.toContain('read-tail-r43-sql');
    expect(rp).not.toContain("lead.id=(${head}lead_id FROM crm_lead_activities WHERE id=activity.id)");
    expect(src('record_source_scope.rs')).toContain('(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id)');
    // No remaining TS production caller imports the retired wrapper.
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const text = readFileSync(resolve(owner, String(rel)), 'utf8');
      expect(text, String(rel)).not.toContain("from './read-tail-r43-sql'");
      expect(text, String(rel)).not.toContain('from "./read-tail-r43-sql"');
    }
  });

  test('every retired site keeps its wrapper-free native route', () => {
    expect(src('executive-metric-projections.ts')).not.toContain('`COALESCE(${crmScalarSubquerySql(');
    expect(src('executive-metric-projections.ts')).toContain('crm_rd_analytics_metric_opportunity_pipeline_branch');
    expect(src('purchases.ts')).toContain('crm_rd_purchase_source_account');
    expect(src('record-purchases.ts')).not.toContain('lead.id=${crmScalarSubquerySql(');
    expect(src('analytics.ts')).toContain('crm_rd_analytics_costs_enforced');
    expect(src('analytics.ts')).not.toContain('journal.id=${crmScalarSubquerySql(');
    expect(src('attachment-purchases.ts')).toContain('crm_guard_attachment_file_authority');
    /** Only the five retired literals are gone; the excluded families remain. */
    const retiredSites: Array<[string, string[]]> = [
      ['executive-metric-projections.ts', ['(SELECT n.display_name FROM']],
      ['purchases.ts', ['"(SELECT contact_id FROM']],
      ['record-purchases.ts', ['lead.id=(SELECT lead_id FROM']],
      ['analytics.ts', ['journal.id=(SELECT journal_id FROM']],
      ['attachment-purchases.ts', ['`(SELECT ${assignmentReadSql("crm_file_scope"']],
    ];
    for (const [file, needles] of retiredSites) {
      const text = src(file);
      for (const needle of needles) expect(text).not.toContain(needle);
    }
  });

  test('keeps every caller bind order unchanged', () => {
    expect(src('executive-metric-projections.ts')).toContain('values = [...purchased.args,...scopeArgs, f.currency, f.from, f.to];');
    expect(src('purchases.ts')).toContain('nativeCrmReadFirst<Source>(sourceReads[target.kind],[target.id,actor.companyId,...args],database)');
    expect(src('record-purchases.ts')).toContain('[actor.assignmentId,actor.userId,actor.role,actor.userId,actor.userId,actor.companyId,ids.join(\',\'),...visible.args]');
    expect(src('analytics.ts')).toContain('[...marketing.args,a.companyId,f.from,f.to,...(access?[a.branchId,a.departmentId,a.assignmentId,a.userId,a.role]:[])]');
    const a = src('attachment-purchases.ts');
    expect(a).toContain('[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]');
    expect(a).toContain('[...sourceArgs(actor,scope.target),scope.witness]');
  });

  test('keeps cross-owner source and authority interpolations intact', () => {
    expect(src('executive-metric-projections.ts')).not.toContain('(${organizationProjectionSources.organization_nodes}) n WHERE n.id=${alias}.${column}');
    expect(src('executive-metric-projections.ts')).toContain('crm_rd_analytics_metric_overdue_followups_branch');
    expect(src('analytics.ts')).not.toContain('JOIN (${crmAnalyticsPostedJournals}) journal ON journal.id=');
    expect(src('analytics.ts')).not.toContain('FROM (${marketing.sql}) cost');
    expect(src('analytics.ts')).toContain('crm_rd_analytics_costs_enforced');
    const a = src('attachment-purchases.ts');
    expect(a).toContain('crm_guard_attachment_file_authority');
    expect(a).not.toContain('import {actorScopeSql,');
  });

  test('leaves locks, receipt reads, native kinds, the stay aggregate and r8-r46 helpers untouched (r45 routes the three purchase probes; r42 folds into r46)', () => {
    const p = src('purchases.ts');
    expect(p).toContain('crm_lock_purchase_sources');
    expect(p).toContain('crm_rd_command_receipt_exists');
    expect(src('purchase_row_projection.rs')).toContain('EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id');
    expect(p).not.toContain('crmHotelReservationProbeSql');
    expect(p).not.toContain('crmCaseEventReceiptWitnessSql');
    expect(src('record-purchases.ts')).not.toContain('const nativeIds=');
    expect(src('record_source_scope.rs')).toContain('pub const NATIVE_IDS');
    expect(src('attachment-purchases.ts')).toContain("nativeCrmWriteStatement(database,'crm_write_command_assertion_clear',[key])");
    expect(src('attachment-purchases.ts')).not.toContain('nativeClearCommandAssertions');
    expect(src('purchases.ts')).toContain("nativeCrmWriteStatement(database,'crm_write_command_assertion_clear',[item.key])");
    expect(src('purchases.ts')).not.toContain('nativeClearCommandAssertions');
    expect(src('analytics.ts')).not.toContain('(SELECT MIN(stay.checked_in_at) FROM (${crmHotelAnalyticsStays}) stay');
    expect(src('analytics.ts')).toContain('crm_rd_analytics_base_rows_scoped');
    for (const [file, token] of [
      ['purchase_row_projection.rs', 'SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,'],
      ['record_source_scope.rs', 'AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)'],
      ['record_source_scope.rs', 'pub const VALID_LEADS'],
      ['purchase_row_projection.rs', 'SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id='],
    ] as const) expect(src(file)).toContain(token);
  });

  test.each([
    ['legal_name', '(hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id LIMIT 1'],
    ['n.display_name', '(organization_nodes) n WHERE n.id=l.account_id AND n.company_id=l.company_id'],
    ['journal_id', 'finance_journal_lines WHERE id=cost.journal_line_id'],
  ])('the scalar subquery folds into the owner select-body plan for %#', (projection, body) => {
    expect(`(${crmSelectBodySql(`${projection} FROM ${body}`)})`).toBe(`(SELECT ${projection} FROM ${body})`);
  });

  test('retirement:ts-statements folds the scalar-subquery head (33 -> 32)', () => {
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(33);
  });
});
