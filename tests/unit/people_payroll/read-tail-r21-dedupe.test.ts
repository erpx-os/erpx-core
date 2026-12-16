import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
import {
  PP_RD21_CLOCK_NOW_MS_SQL,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r21-sources';
import { rosterNotificationReadScope } from '../../../modules/people-payroll/server/src/adapters/roster-notification-purchases';
import { currentAssignmentReadScope } from '@erpx/identity-access-server/public/record-source-authority';
import { rosterNotificationDepartmentScope } from '@erpx/organization-server/public/roster-source-scope';
import { platformOwnerProjectionSources } from '../../../modules/people-payroll/server/src/adapters/platform-owner-projection-sources';
import { purchasedCapabilityPredicate } from '@erpx/commercial-server/public/purchased-capability-sql';

// The roster scope borrows identity control-read fragments at call time;
// pin that seam to a fixed projection so both the live builder and this
// oracle compose the same borrowed bytes without a native fixture.
vi.mock('../../../modules/identity-access/server/src/adapters/native-control-read-plan', async (importOriginal) => {
  const orig = await importOriginal() as Record<string, unknown>;
  return {
    ...orig,
    identitySourceSql: () => '(SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments)',
    planIdentityControlRead: () => new Promise(() => {}),
  };
});

// Retired fragments now owned by the Rust registries. Byte-identity oracles only.
const ACTIVE_STAFF_HEAD = (() => {
  const rust = readFileSync(new URL('../../../modules/operations/server/src/adapters/native_operations_read_sql.rs', import.meta.url), 'utf8');
  const match = /const SQL_STAFF_PEOPLE: &str = r#"(.*?)"#;/s.exec(rust);
  if (!match) throw new Error('SQL_STAFF_PEOPLE missing in native_operations_read_sql.rs');
  const tail = ' AND (?::text IS NULL OR e.department_id=?)';
  const end = match[1]!.indexOf(tail);
  if (end < 0) throw new Error('staff head tail missing in SQL_STAFF_PEOPLE');
  return match[1]!.slice(0, end);
})();
const SCOPE_COMPANY = 'WITH scope AS(SELECT ?::text company_id';
const RUN_POSTED_GUARD = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted' AND version=?)";
const DRAFT_GUARD = "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND version=? AND status='draft')";

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);

const literals = [
  PP_RD21_CLOCK_NOW_MS_SQL,
  SCOPE_COMPANY,
  RUN_POSTED_GUARD,
  DRAFT_GUARD,
];

describe('People Payroll read-tail r21 byte-identical dedupe', () => {
  test('canonical constants/builders own the exact read-only fragments', () => {
    expect(PP_RD21_CLOCK_NOW_MS_SQL).toBe(`(SELECT ${packageClockSql} now_ms)`);
    expect(src('native_read_sql.rs')).toContain(SCOPE_COMPANY);
    const guards = src('native_guard_sql.rs');
    expect(guards).toContain(`condition: ${quoted(RUN_POSTED_GUARD)},`);
    expect(guards).toContain(`condition: "${DRAFT_GUARD}"`);
    for (const sql of literals) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('each family has one shared symbol and composed callers keep no local copy', () => {
    const families = [
      { name: 'PP_RD21_CLOCK_NOW_MS_SQL', literal: PP_RD21_CLOCK_NOW_MS_SQL, callers: [] as [string, number][] },
    ];
    for (const f of families) {
      for (const [name, count] of f.callers) {
        const s = src(name);
        expect(s, name).not.toContain(quoted(f.literal));
        expect(s.match(new RegExp(f.name, 'g')) ?? [], name).toHaveLength(count + 1);
      }
    }
    expect(src('record-purchases.ts')).not.toContain('MATERIALIZED ${PP_RD21_CLOCK_NOW_MS_SQL}');
    expect(src('record-purchases.ts')).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    expect(src('record-purchases.ts')).not.toContain('SELECT ');
    expect(src('record-purchases.ts')).toContain("from './record-purchase-sources.json'");
    expect(src('expense-record-purchases.ts')).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    expect(src('expense-record-purchases.ts')).not.toContain('SELECT ');
    expect(src('expense-record-purchases.ts')).toContain("from './expense-record-purchase-sources.json'");
    expect(src('workforce-record-purchases.ts')).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    expect(src('workforce-record-purchases.ts')).not.toContain('SELECT ');
    expect(src('workforce-record-purchases.ts')).toContain("from './workforce-record-purchase-sources.json'");
    expect(src('roster-notification-purchases.ts')).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    expect(src('roster-notification-purchases.ts')).not.toContain('SELECT ');
    expect(src('roster-notification-purchases.ts')).toContain("from './roster-notification-sources.json'");
    expect(src('expense-company-history-scope.ts')).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    expect(src('expense-company-history-scope.ts')).toContain('"ENFORCED"');
    expect(src('package-obligations.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('package-obligations.ts')).toContain("'people_payroll_rd_package_obligation_facts'");
    expect(src('benefits-package-obligations.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('benefits-package-obligations.ts')).toContain('people_payroll_rd_benefits_package_obligations');
    expect(src('talent-package-obligations.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('talent-package-obligations.ts')).toContain('people_payroll_rd_talent_package_obligations');
    expect(src('final-pay-cancellation-terminal-sources.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('final-pay-cancellation-terminal-sources.ts')).toContain('people_payroll_rd_final_pay_cancellation_terminal');
    expect(src('payroll-payslips.ts')).toContain("pp_guard_payslip_source_run");
    expect(src('expense-ai-source.ts')).toContain('PP_GUARD_EXPENSE_AI_EXISTS');
  });

  test('the Rust JSON contract owns the clock fragment and the TS adapter carries no copy', () => {
    const s = src('pp-read-tail-r21-sources.ts');
    const json = src('pp-read-tail-r21-sources.json');
    expect(s.split(quoted(PP_RD21_CLOCK_NOW_MS_SQL))).toHaveLength(1);
    expect(json.split(quoted(PP_RD21_CLOCK_NOW_MS_SQL))).toHaveLength(2);
    expect(s).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(s).not.toContain('ppRd21IdCompanyStatusVersionGuard');
    expect(s).not.toContain('ppRd21IdVersionStatusGuard');
    expect(s).not.toContain('WITH scope AS(SELECT ?::text company_id');
  });

  test('roster notification scope renders byte-identical to the retired TS composition', async () => {
    const base = { companyId: 'co1', userId: 'u1', branchId: 'b1', departmentId: 'd1', assignmentId: 'a1', role: 'manager', holdingId: 'h1' };
    const actors = [
      { ...base },
      { ...base, authority: { sessionId: 's1', assignmentId: 'a1', companyId: 'co1', userId: 'u1', revision: 3, assignmentVersion: 7 } },
      { ...base, iam: { hrAppointmentVersion: 5, roleRevision: 11, queuedAssignmentVersion: 9, identityVersion: 13, emergencyUntil: 99 } },
      { ...base, authority: { sessionId: 's1', assignmentId: 'a1', companyId: 'co1', userId: 'u1', revision: 3, assignmentVersion: 7 }, iam: { hrAppointmentVersion: 5, roleRevision: 11, queuedAssignmentVersion: 9, identityVersion: 13, emergencyUntil: 99 } },
      { ...base, permissions: ['roster.read', 'roster.manage', 'roster.approve'] },
      { ...base, iam: { permissions: [] } },
    ] as unknown as Parameters<typeof rosterNotificationReadScope>[0][];
    for (const actor of actors) {
      for (const surface of ['staff', 'inbox'] as const) {
        for (const coverageAsOf of [undefined, 1700000000000] as const) {
          expect(await rosterNotificationReadScope(actor, surface, coverageAsOf)).toEqual(await expectedRosterScope(actor, surface, coverageAsOf));
        }
      }
    }
  });

  test('worktree read-only SELECT count is strictly lower than the recorded 1523 r20 baseline', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1523);
    expect(total).toBe(0);
    const wordTotal = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/\bSELECT\b/g) ?? []).length, 0);
    expect(wordTotal).toBe(0);
    const insertTotal = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/\bINSERT\b/g) ?? []).length, 0);
    expect(insertTotal).toBe(0);
    const updateTotal = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/\bUPDATE\b/g) ?? []).length, 0);
    expect(updateTotal).toBe(0);
    const deleteTotal = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/\bDELETE\b/g) ?? []).length, 0);
    expect(deleteTotal).toBe(0);
    const lowerTotal = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/\bselect\b/g) ?? []).length, 0);
    expect(lowerTotal).toBe(0);
    // Sole surviving bare hit: EXCEPTION_SELECTOR_REQUIRED at
    // application/spending-templates.ts:7, kept byte-identical with its Rust twin.
    const bareFiles = files
      .filter((p) => /SELECT/.test(readFileSync(p, 'utf8')))
      .map((p) => p.pathname);
    expect(bareFiles).toHaveLength(1);
    expect(bareFiles[0]).toContain('application/spending-templates.ts');
    const bareTotal = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT/g) ?? []).length, 0);
    expect(bareTotal).toBe(1);
  });
});

// Retired TS composition oracle for rosterNotificationReadScope (HEAD
// roster-notification-purchases.ts), kept here so the Rust-owned contract
// templates stay byte-identical to the builders they froze.
// Frozen copy of the retired `rosterCoverageGapSql` ('notification' mode)
// builder from organization roster-source-scope.ts. Its production bytes now
// live in the Rust-owned roster-notification-sources.json coverage templates
// (Rust port: ROSTER_READ_GAPS parameters mode in organization_owner_write.rs);
// this local copy keeps the oracle below byte-independent of the live contract.
const people_payrollPlatformSources = platformOwnerProjectionSources;
function rosterCoverageGapSql(mode: 'notification' = 'notification') {
 const sql=`SELECT p.id person_id,p.legal_name,e.id engagement_id,?::date::text week_start
    FROM (${people_payrollPlatformSources.hr_people}) p JOIN (${people_payrollPlatformSources.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id
    JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 AND pos.roster_required=1
    WHERE p.company_id=? AND e.department_id=? AND p.status='active' AND p.merged_into_id IS NULL
      AND e.status='active' AND e.start_date::date<=(?::date+6) AND (e.end_date IS NULL OR e.end_date::date>=?::date)
      AND EXISTS (SELECT 1 FROM generate_series(0,6) AS day_offset(offset_days)
        CROSS JOIN LATERAL (SELECT ?::date + day_offset.offset_days AS calendar_day) day
        WHERE (extract(isodow FROM day.calendar_day)<=5 OR NOT EXISTS (
          SELECT 1 FROM generate_series(0,6) AS weekday_offset(offset_days)
          CROSS JOIN LATERAL (SELECT ?::date + weekday_offset.offset_days AS calendar_day) weekday
          WHERE extract(isodow FROM weekday.calendar_day)<=5 AND weekday.calendar_day>=e.start_date::date
            AND (e.end_date IS NULL OR weekday.calendar_day<=e.end_date::date)))
        AND day.calendar_day>=e.start_date::date AND (e.end_date IS NULL OR day.calendar_day<=e.end_date::date)
        AND NOT EXISTS (SELECT 1 FROM (${people_payrollPlatformSources.leave_requests}) l LEFT JOIN (${people_payrollPlatformSources.employees}) emp ON emp.id=l.employee_id AND emp.company_id=l.company_id
          WHERE l.company_id=e.company_id AND l.state='approved' AND coalesce(l.person_id,emp.person_id)=p.id
          AND (EXISTS (SELECT 1 FROM (${people_payrollPlatformSources.leave_day_segments}) ds WHERE ds.request_id=l.id AND ds.company_id=l.company_id AND ds.leave_date::date=day.calendar_day AND ds.segment='full')
            OR NOT EXISTS (SELECT 1 FROM (${people_payrollPlatformSources.leave_day_segments}) ds WHERE ds.request_id=l.id) AND day.calendar_day BETWEEN l.start_date::date AND coalesce(l.end_date::date,l.start_date::date+l.days::int-1)
              AND (day.calendar_day<>l.start_date::date OR l.start_segment='full') AND (l.end_date IS NULL OR day.calendar_day<>l.end_date::date OR l.end_segment='full'))))
      AND NOT EXISTS (SELECT 1 FROM (${people_payrollPlatformSources.people_roster_assignments}) a JOIN (${people_payrollPlatformSources.people_roster_shifts}) s ON s.id=a.shift_id AND s.state='active'
        JOIN (${people_payrollPlatformSources.people_roster_weeks}) w ON w.id=s.week_id WHERE w.company_id=e.company_id AND w.department_id=e.department_id AND w.week_start=?::date
        AND a.engagement_id=e.id AND a.state='assigned') ORDER BY p.legal_name,p.id`;
 const fields=['roster_source.week_start','roster_source.company_id','roster_source.department_id',...Array<string>(5).fill('roster_source.week_start')];let index=0;
 return sql.replace(/\?/g,()=>fields[index++]);
}
async function expectedRosterScope(actor: Parameters<typeof rosterNotificationReadScope>[0], surface: 'staff' | 'inbox', coverageAsOf?: number) {
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type';
  const id = surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id';
  const company = surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const source = async (kind: 'week' | 'request' | 'coverage') => {
    const department = rosterNotificationDepartmentScope(actor);
    const current = await currentAssignmentReadScope(actor, 'workforce_actor_scope');
    const permissions = await Promise.all((['roster.read', 'roster.manage', 'roster.approve'] as const).map((permission) => currentAssignmentReadScope(actor, 'workforce_actor_scope', permission)));
    const manager = `(${permissions.map((permission) => `(${permission.where})`).join(' OR ')})`;
    let parameter = 0;
    const staff = ACTIVE_STAFF_HEAD.replace(/\?/g, () => (parameter++ === 0 ? '?' : '(SELECT now_ms FROM roster_source_clock)'));
    const cte = `WITH roster_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL},roster_actor_candidates AS MATERIALIZED(${staff} AND p.user_id=?),roster_self AS(SELECT person_id,department_id FROM roster_actor_candidates WHERE (SELECT count(*) FROM roster_actor_candidates)=1)`;
    let from: string, policy: string, policyArgs: (string | number | null)[];
    if (kind === 'coverage') {
      const manage = await currentAssignmentReadScope(actor, 'workforce_actor_scope', 'roster.manage');
      from = `(SELECT parsed.parts[1] department_id,CASE WHEN pg_input_is_valid(parsed.parts[2],'date') THEN parsed.parts[2]::date::text END week_start,parsed.parts[3] person_id,${company} company_id FROM(SELECT regexp_match(${id},'^(.*):([0-9]{4}-[0-9]{2}-[0-9]{2}):([^:]+)$') parts)parsed) coverage_input JOIN(SELECT id,company_id,branch_id FROM organization_nodes WHERE kind='department' AND status='active')roster_department ON roster_department.id=coverage_input.department_id AND roster_department.company_id=coverage_input.company_id CROSS JOIN LATERAL(SELECT coverage_input.*,roster_department.branch_id)roster_source`;
      const coverageClock = coverageAsOf === undefined ? 'to_timestamp((SELECT now_ms FROM roster_source_clock)::double precision/1000.0)' : 'to_timestamp(?::double precision/1000.0)';
      const localWeek = `date_trunc('week',${coverageClock} AT TIME ZONE 'Asia/Bangkok')`;
      policy = `(${manage.where}) AND roster_source.week_start IN(to_char(${localWeek},'YYYY-MM-DD'),to_char(${localWeek}+interval '7 days','YYYY-MM-DD')) AND EXISTS(SELECT 1 FROM(${rosterCoverageGapSql('notification')})current_gap WHERE current_gap.person_id=roster_source.person_id)`;
      policyArgs = [...manage.args, ...(coverageAsOf === undefined ? [] : [coverageAsOf, coverageAsOf])];
    } else {
      from = kind === 'week'
        ? `people_roster_weeks roster_week CROSS JOIN LATERAL(SELECT roster_week.id,roster_week.company_id,roster_week.branch_id,roster_week.department_id,roster_week.state)roster_source`
        : `people_roster_requests roster_request JOIN people_roster_shifts roster_shift ON roster_shift.id=roster_request.target_shift_id JOIN people_roster_weeks roster_week ON roster_week.id=roster_shift.week_id AND roster_week.company_id=roster_request.company_id CROSS JOIN LATERAL(SELECT roster_request.id,roster_request.company_id,roster_week.branch_id,roster_week.department_id,roster_week.state)roster_source`;
      policy = kind === 'week'
        ? `(${manager} OR roster_source.state='published' AND EXISTS(SELECT 1 FROM roster_self WHERE roster_self.department_id=roster_source.department_id))`
        : `(${manager} OR EXISTS(SELECT 1 FROM roster_self WHERE roster_self.department_id=roster_source.department_id) AND EXISTS(SELECT 1 FROM hr_people participant WHERE participant.company_id=roster_source.company_id AND participant.id IN(roster_request.requester_person_id,roster_request.coworker_person_id) AND iam_same_person(participant.user_id,?,participant.company_id)))`;
      policyArgs = [...permissions.flatMap((permission) => permission.args), ...(kind === 'request' ? [actor.userId] : [])];
    }
    return {
      sql: `${cte} SELECT 1 FROM ${from} CROSS JOIN roster_source_clock CROSS JOIN LATERAL(SELECT roster_source.company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ${kind === 'coverage' ? 'TRUE' : `roster_source.id=${id}`} AND roster_source.company_id=${company} AND (${current.where}) AND (${department.where}) AND (${policy}) AND ${purchasedCapabilityPredicate('roster_source.company_id', 'people.workforce', 'history', 'roster_source_clock.now_ms')}`,
      args: [actor.companyId, actor.userId, actor.branchId, actor.departmentId, ...current.args, ...department.args, ...policyArgs],
    };
  };
  const queries = await Promise.all((['week', 'request', 'coverage'] as const).map((kind) => source(kind)));
  return {
    where: `(${type} NOT IN('roster_week','roster_request','roster_coverage') OR ${queries.map((query, index) => `(${type}='roster_${(['week', 'request', 'coverage'] as const)[index]}' AND EXISTS(${query.sql}))`).join(' OR ')})`,
    args: queries.flatMap((query) => query.args),
  };
}
