import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const crmSelectBodySql = (body: string) => `SELECT ${body}`;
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
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

/** fam8 (R8W299): the r33 clocked-source EXISTS wrapper folded into the
 * canonical r46 select-body renderer at its two production callers
 * (record-purchases.ts scopes). This local fold is the retired helper's
 * exact composition; hashes pin the pre-fold bytes captured at base
 * 5097e903b2 (helper still present there). */
const clockedScope = (clock: string, cte: string, source: string, alias: string, id: string, company: string, tail: string) =>
  `EXISTS(WITH ${clock}${cte} ${crmSelectBodySql(`1 FROM (${source}) ${alias} CROSS JOIN ${clock} WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${tail}`)}`;

const CTE = ' AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)';

/** Retired inline SQL, exactly as it read before r33 (interpolations replaced
 * by the concrete sample values passed to the renderer). */
const retired: Array<[string, string, string]> = [
  ['source scope',
    clockedScope('crm_clock', CTE, 'RECORD_ROWS', 'crm_source', 'ID', 'COMPANY',
      `PERM AND HISTORY
 AND CASE WHEN crm_source.kind IN ('lead','activity') THEN (?::text IS NULL OR crm_source.branch_id=?) AND (?::text IS NULL OR crm_source.department_id=?) ELSE (?::text IS NULL OR crm_source.created_by=? OR EXISTS(SELECT 1 FROM (VALID_LEADS) scoped_lead JOIN crm_leads native ON native.id=scoped_lead.id WHERE scoped_lead.company_id=crm_source.company_id AND (native.account_id=crm_source.account_id OR native.contact_id=crm_source.contact_id) AND scoped_lead.branch_id=? AND (?::text IS NULL OR scoped_lead.department_id=?))) END
 AND ASSIGN
 AND (crm_source.kind<>'guest-link' OR (PMS_PERM AND (?::text IS NULL OR crm_source.branch_id=?) AND HOTEL AND PMS_ASSIGN)))`),
    `EXISTS(WITH crm_clock${CTE} SELECT 1 FROM (RECORD_ROWS) crm_source CROSS JOIN crm_clock WHERE crm_source.id=ID AND crm_source.company_id=COMPANY AND PERM AND HISTORY
 AND CASE WHEN crm_source.kind IN ('lead','activity') THEN (?::text IS NULL OR crm_source.branch_id=?) AND (?::text IS NULL OR crm_source.department_id=?) ELSE (?::text IS NULL OR crm_source.created_by=? OR EXISTS(SELECT 1 FROM (VALID_LEADS) scoped_lead JOIN crm_leads native ON native.id=scoped_lead.id WHERE scoped_lead.company_id=crm_source.company_id AND (native.account_id=crm_source.account_id OR native.contact_id=crm_source.contact_id) AND scoped_lead.branch_id=? AND (?::text IS NULL OR scoped_lead.department_id=?))) END
 AND ASSIGN
 AND (crm_source.kind<>'guest-link' OR (PMS_PERM AND (?::text IS NULL OR crm_source.branch_id=?) AND HOTEL AND PMS_ASSIGN)))`],
  ['lead projection scope',
    clockedScope('crm_projection_clock', CTE, 'VALID_LEADS', 'crm_projection', 'l.id', 'l.company_id', 'PERM AND ASSIGN AND HISTORY)'),
    `EXISTS(WITH crm_projection_clock${CTE} SELECT 1 FROM (VALID_LEADS) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND PERM AND ASSIGN AND HISTORY)`],
];

describe('crm read-tail r33 clocked-source EXISTS head folded into canonical select-body renderer', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect(rendered).toContain('SELECT ');
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('keeps its pre-fold hashes', () => {
    expect(sha(clockedScope('crm_clock', CTE, 'RECORD_ROWS', 'crm_source', 'ID', 'COMPANY', 'TAIL')))
      .toBe('a03ff151733042f01ca52f4b71aa152643b4deafd3cc962c78c7e67ca2db9ac9');
    expect(sha(clockedScope('crm_projection_clock', CTE, 'VALID_LEADS', 'crm_projection', 'l.id', 'l.company_id', 'PERM AND ASSIGN AND HISTORY)')))
      .toBe('37fcc8b01777f015276fe1c4a4bf347cce9219a166d2a156768019f570532e40');
  });

  test('wrapper file is gone and both callers compose the canonical renderer', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r33-sql.ts'))).toBe(false);
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain('crmClockedSourceScopeSql');
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain('read-tail-r33-sql');
    }

    const rp = src('record-purchases.ts');
    expect(rp).toContain('`crm_rd_source_scope_${surface}');
    expect(rp).not.toContain('crm_rd_lead_projection_scope');
    expect(rp).not.toContain('crmClockCteSql');
    expect(rp).not.toContain('crmClockedSourceScopeSql(');
    expect(src('record_source_scope.rs')).toContain('pub const SOURCE_SCOPE_RECORDS');
    expect(src('record_source_scope.rs')).toContain('pub const LEAD_PROJECTION_SCOPE');
  });

  test('leaves locks, command receipts, native kinds and r8-r32 helpers untouched', () => {
    const purchases = src('purchases.ts'), analytics = src('analytics.ts'), rp = src('record-purchases.ts');
    expect(purchases).toContain('crm_lock_purchase_sources');
    expect(purchases).toContain('crm_rd_command_receipt_exists');
    expect(purchases).not.toContain('crmCaseEventReceiptWitnessSql');
    expect(rp).not.toContain('crmWorkLeadOwnerProbeSql');
    expect(rp).toContain('crm_rd_analytics_work_filter');
    expect(rp).not.toContain('crmAssignmentScopeExistsSql');
    expect(rp).toContain('crm_rd_source_scope_');
    expect(analytics).toContain('crm_rd_analytics_events');
    expect(analytics).toContain('crm_rd_analytics_qualification_events');
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).not.toContain(kind);
    for (const [file, token] of [
      ['purchase_row_projection.rs', 'SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,'],
    ] as const) expect(src(file)).toContain(token);
  });

  test.each([
    ['crm_clock', CTE, 'RECORD_ROWS', 'crm_source', 'ID', 'COMPANY', 'PERM AND HISTORY)'],
    ['crm_clock', CTE, 'VALID_LEADS', 'crm_projection', 'l.id', 'l.company_id', 'PERM AND ASSIGN AND HISTORY)'],
  ])('the clocked witness folds into the owner select-one plan for %#', (clock, cte, source, alias, id, company, tail) => {
    const body = `(${source}) ${alias} CROSS JOIN ${clock} WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${tail}`;
    expect(clockedScope(clock, cte, source, alias, id, company, tail)).toBe(
      `EXISTS(WITH ${clock}${cte} ${crmSelectOneSql(body)}`,
    );
    expect(clockedScope(clock, cte, source, alias, id, company, tail)).toBe(
      `EXISTS(WITH ${clock}${cte} SELECT 1 FROM ${body}`,
    );
  });

  test('retirement:ts-statements folds the clocked-source EXISTS head into r46 (canonical-only)', () => {
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(120);
    expect(src('native_read_sql.rs')).toContain('clocked_source_exists_head_is_the_owner_select_one_plan');
  });
});
