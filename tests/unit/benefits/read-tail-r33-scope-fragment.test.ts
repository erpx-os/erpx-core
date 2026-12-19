import { afterAll, beforeAll, describe, expect, test, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { hasPermission } from '../../../platform/contracts/src/permissions';
import { hasModuleAccess } from '../../../platform/catalogue/src/module-access';
import { currentAssignmentReadScope } from '../../../modules/identity-access/server/src/adapters/record-source-authority';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
import { packageClockSql, purchasedCapabilityPredicate } from '../../../modules/commercial/server/src/adapters/purchased-capability-sql';
import { benefitAttachmentPeopleSources as people } from '../../../modules/people-payroll/server/src/public/benefits-owner-facts';

// Byte oracle: replica of the retired TS fragment builder in
// record-purchases.ts (visible() + benefitSourceReadScope wrappers, scheduled
// segment = the non-production 'TRUE' form). The retired TS probe/assignment
// builders survive only as the test-local literals below; the registered
// Rust scope-fragment kinds must reproduce the replica byte-for-byte for
// every census shape.

const assignmentGuard = "SELECT 1 FROM assignments selected WHERE selected.id=? AND ((selected.role LIKE 'custom_%' AND iam_role_allows(selected.role,selected.company_id,'module.benefits')) OR (selected.role NOT LIKE 'custom_%' AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('benefits'::text))))";
const sourceProbe = (source: string, alias: string) => `SELECT 1 FROM (${source}) ${alias}`;
const clock = `(SELECT ${packageClockSql} now_ms)`;
const activeEngagementScope = `EXISTS(${sourceProbe(people.engagements, 'e')} WHERE e.person_id=p.id AND e.company_id=p.company_id AND e.status='active')`;
const nativeSourceArm = (kind: string, table: string, first = false, person = false, join = '') => {
  const user = person ? 'p.user_id' : 'NULL::text';
  const current = person ? `p.status='active' AND p.merged_into_id IS NULL AND ${activeEngagementScope}` : 'TRUE';
  return `SELECT r.id,r.company_id,'${kind}'${first ? ' kind' : ''},${user}${first ? ' person_user_id' : ''},${current}${first ? ' current_person' : ''} FROM ${table} r${join}${person ? ` JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id` : ''}`;
};
const nativeSources = `${nativeSourceArm('plan', 'benefit_plans', true)}
 UNION ALL ${nativeSourceArm('window', 'benefit_enrollment_windows')}
 UNION ALL ${nativeSourceArm('dependent', 'benefit_dependents', false, true)}
 UNION ALL ${nativeSourceArm('election', 'benefit_elections', false, true, ' JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id')}`;
const probeFor = (alias: string) => sourceProbe(nativeSources, alias);
const actualProbe = `${probeFor('benefit_actual')} WHERE`;

type Actor = ReturnType<typeof actor>;
const actor = (o: { perm: boolean; rev: boolean; auth: boolean; hr: boolean }) => ({
  modules: o.perm ? ['benefits'] : [],
  permissions: [...(o.perm ? ['records.read'] : []), ...(o.rev ? ['benefits.review'] : [])],
  role: 'benefits-actor',
  branchId: 'branch-1',
  departmentId: 'dept-1',
  companyId: 'company-1',
  assignmentId: 'assignment-1',
  userId: 'user-1',
  authority: o.auth ? { sessionId: 'session-1', revision: 3, assignmentVersion: 4 } : undefined,
  iam: {
    permissions: [...(o.perm ? ['records.read'] : []), ...(o.rev ? ['benefits.review'] : [])],
    identityVersion: 5,
    roleRevision: 6,
    emergencyUntil: null,
    ...(o.hr ? { hrAppointmentVersion: 7 } : {}),
  },
});

async function visibleReplica(a: Actor, id: string, company: string, purchased: boolean, electionOnly: boolean) {
  const current = await currentAssignmentReadScope(a as never, 'workforce_actor_scope');
  const read = hasModuleAccess(a.modules, 'benefits') && hasPermission(a as never, 'records.read');
  const review = hasPermission(a as never, 'benefits.review') ? "iam_role_allows(?,?,'benefits.review')" : 'FALSE';
  const reviewArgs = hasPermission(a as never, 'benefits.review') ? [a.role, a.companyId] : [];
  return {
    sql: `EXISTS(WITH benefit_source_clock AS MATERIALIZED${clock} ${probeFor('benefit_source')} CROSS JOIN benefit_source_clock CROSS JOIN LATERAL(SELECT benefit_source.company_id,?::text branch_id,?::text department_id)workforce_actor_scope
 WHERE benefit_source.id=${id} AND benefit_source.company_id=${company} AND ${electionOnly ? "benefit_source.kind='election'" : 'TRUE'} AND ${read ? 'TRUE' : 'FALSE'} AND ${current.where} AND iam_role_allows(?,?,'records.read') AND EXISTS(${assignmentGuard})
 AND (benefit_source.kind IN ('plan','window') OR (benefit_source.person_user_id=? AND benefit_source.current_person) OR (benefit_source.kind='election' AND ${review}))
 AND ${purchased ? purchasedCapabilityPredicate('benefit_source.company_id', 'people.benefits', 'history', 'benefit_source_clock.now_ms') : 'TRUE'} AND ${'TRUE'})`,
    args: [a.branchId, a.departmentId, ...current.args, a.role, a.companyId, a.assignmentId, a.userId, ...reviewArgs],
  };
}

async function scopeReplica(a: Actor, surface: 'records' | 'staff' | 'inbox') {
  const id = surface === 'records' ? 'workspace_records.id' : surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id';
  const company = surface === 'records' ? 'workspace_records.company_id' : surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type';
  const source = await visibleReplica(a, id, company, true, surface !== 'records');
  if (surface !== 'records') return { where: `(${type}<>'benefit_election' OR ${source.sql})`, args: source.args };
  return {
    where: `(NOT EXISTS(${actualProbe} benefit_actual.id=${id}) OR ${source.sql}) AND (module_id<>'benefits' OR EXISTS(SELECT 1 FROM${clock}benefit_generic_clock WHERE ${purchasedCapabilityPredicate(company, 'people.benefits', 'history', 'benefit_generic_clock.now_ms')}))`,
    args: source.args,
  };
}

// Retired string-classification dispatch (requireBenefitWorkspaceRecordRead).
const oldWorkspaceKind = (where: string, argsLength: number) => {
  if (!where.endsWith('AND TRUE)')) return '';
  const perm = where.includes('AND TRUE AND EXISTS(') ? 'perm' : where.includes('AND FALSE AND EXISTS(') ? 'noperm' : '';
  const review = where.includes("benefit_source.kind='election' AND iam_role_allows(?,?,'benefits.review')") ? 'rev' : where.includes("benefit_source.kind='election' AND FALSE") ? 'norev' : '';
  if (!perm || !review) return '';
  const current = (review === 'rev' ? { 24: 'noauth_nohr', 28: 'noauth_hr', 30: 'auth_nohr', 34: 'auth_hr' } : { 22: 'noauth_nohr', 26: 'noauth_hr', 28: 'auth_nohr', 32: 'auth_hr' } as Record<number, string>)[argsLength] ?? '';
  if (!current) return '';
  return `benefits_rd_workspace_record_read_${perm}_${review}_${current}`;
};

const rust = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/adapters/native_owner_read_sql.rs'), 'utf8');
const guardOracle: Record<string, string> = {};
const controlRust = readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src/adapters/control_read_plan.rs'), 'utf8');
for (const m of controlRust.matchAll(/pub const SQL_(GUARD|TAIL)_([A-Z0-9_]+): &str =\s*"((?:[^"\\]|\\.)*)";/g))
  guardOracle[`pc_${m[1]!.toLowerCase()}_${m[2]!.toLowerCase()}`] = m[3]!.replace(/\\"/g, '"');
beforeAll(() => setIdentityControlReadForTest(async kind => ({ sql: guardOracle[kind] ?? '', values: [] })));
afterAll(() => setIdentityControlReadForTest(undefined));
const kindSql = (kind: string): string => {
  const m = rust.match(new RegExp(`"${kind}"`));
  if (!m) throw new Error(`kind ${kind} not registered`);
  const after = rust.slice(m.index!);
  const sql = after.match(/r#"(.*?)"#;/s);
  if (!sql) throw new Error(`sql for ${kind} not found`);
  return sql[1];
};
const kindBinds = (kind: string): number => {
  const m = rust.match(new RegExp(`"${kind}"`));
  const after = rust.slice(m!.index!);
  const b = after.match(/bind_count: (\d+),/);
  if (!b) throw new Error(`bind_count for ${kind} not found`);
  return Number(b[1]);
};

const shapes = [
  { perm: true, rev: true, auth: false, hr: false },
  { perm: true, rev: true, auth: false, hr: true },
  { perm: true, rev: true, auth: true, hr: false },
  { perm: true, rev: true, auth: true, hr: true },
  { perm: true, rev: false, auth: false, hr: false },
  { perm: true, rev: false, auth: false, hr: true },
  { perm: true, rev: false, auth: true, hr: false },
  { perm: true, rev: false, auth: true, hr: true },
  { perm: false, rev: true, auth: false, hr: false },
  { perm: false, rev: true, auth: false, hr: true },
  { perm: false, rev: true, auth: true, hr: false },
  { perm: false, rev: true, auth: true, hr: true },
  { perm: false, rev: false, auth: false, hr: false },
  { perm: false, rev: false, auth: false, hr: true },
  { perm: false, rev: false, auth: true, hr: false },
  { perm: false, rev: false, auth: true, hr: true },
] as const;

const suffix = async (a: Actor) => {
  const current = await currentAssignmentReadScope(a as never, 'workforce_actor_scope');
  const perm = hasModuleAccess(a.modules, 'benefits') && hasPermission(a as never, 'records.read');
  const rev = hasPermission(a as never, 'benefits.review');
  const shape = ({ 16: 'noauth_nohr', 20: 'noauth_hr', 22: 'auth_nohr', 26: 'auth_hr' } as Record<number, string>)[current.args.length] ?? '';
  return `${perm ? 'perm' : 'noperm'}_${rev ? 'rev' : 'norev'}_${shape}`;
};

describe('benefits r33 scope-fragment native kinds', () => {
  test('all 48 read kinds reproduce the retired fragment byte-for-byte', async () => {
    for (const surface of ['records', 'staff', 'inbox'] as const) {
      for (const shape of shapes) {
        const a = actor(shape);
        const kind = `benefits_rd_scope_fragment_${surface}_${await suffix(a)}`;
        const expected = await scopeReplica(a, surface);
        expect(kindSql(kind), kind).toBe(expected.where);
        expect(kindBinds(kind), kind).toBe(expected.args.length);
        expect(kindSql(kind).match(/\?/g) ?? [], kind).toHaveLength(expected.args.length);
      }
    }
  });

  test('eng templates are read kinds with the scheduled segment swapped once', async () => {
    for (const surface of ['records', 'staff', 'inbox'] as const) {
      for (const shape of shapes) {
        const a = actor(shape);
        const engKind = `benefits_rd_scope_fragment_eng_${surface}_${await suffix(a)}`;
        const readKind = `benefits_rd_scope_fragment_${surface}_${await suffix(a)}`;
        const eng = kindSql(engKind);
        expect(eng.match(/__ENG_SCHEDULED__/g) ?? [], engKind).toHaveLength(1);
        expect(eng.replace('__ENG_SCHEDULED__', 'TRUE'), engKind).toBe(kindSql(readKind));
        expect(kindBinds(engKind), engKind).toBe(kindBinds(readKind));
      }
    }
  });

  test('facts-based dispatch reproduces the retired string classification', async () => {
    for (const shape of shapes) {
      const a = actor(shape);
      const rendered = await visibleReplica(a, 'benefit_input.id', 'benefit_input.company_id', false, false);
      expect(oldWorkspaceKind(rendered.sql, rendered.args.length)).toBe(`benefits_rd_workspace_record_read_${await suffix(a)}`);
    }
  });

  test('TS scope endpoint is retired; fragments plan through the native sourceScope branch', () => {
    const record = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/adapters/record-purchases.ts'), 'utf8');
    expect(record.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(record).not.toContain('function visible(');
    expect(record).not.toContain('nativeSourceArm');
    expect(record).not.toContain('workspaceRecordKind');
    expect(record).not.toContain('benefitSourceReadScope');
    expect(record).not.toContain('nativeBenefitReadPlan');
    expect(record).not.toContain('nativeBenefitEngReadPlan');
    expect(record).not.toContain("benefits_rd_scope_fragment_${surface}_");
    expect(record).not.toContain('purchasedCapabilityPredicate');
    expect(record).toContain('filterBenefitWork');
    expect(record).toContain('benefitMetricHistoryAccess');
    const pub = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/public/record-purchases.ts'), 'utf8');
    expect(pub).not.toContain('benefitSourceReadScope');
    expect(pub).toContain('filterBenefitWork');
    expect(pub).toContain('benefitMetricHistoryAccess');
    const bridge = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/adapters/native-benefit-read.ts'), 'utf8');
    expect(bridge).toContain('nativeBenefitSourceScopeFragment');
    expect(bridge).toContain('sourceScope');
    const route = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/adapters/command_http.rs'), 'utf8');
    expect(route).toContain('plan_source_scope');
    expect(route).toContain('benefit_source_read_scope_staff');
    expect(route).toContain('benefit_source_read_scope_inbox');
  });

  test('native Rust scope fn dispatches records/staff/inbox surfaces', () => {
    const scope = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/adapters/benefit_source_read_scope.rs'), 'utf8');
    const pubScope = readFileSync(resolve(__dirname, '../../../modules/benefits/server/src/public/benefit_source_read_scope.rs'), 'utf8');
    for (const surface of ['records', 'staff', 'inbox'] as const) {
      expect(scope).toContain(`pub fn benefit_source_read_scope_${surface}(`);
      expect(scope).toContain(`benefit_source_read_scope_surface("${surface}", actor, scheduled)`);
      expect(pubScope).toContain(`benefit_source_read_scope_${surface}`);
    }
    expect(scope).toContain('benefits_rd_scope_fragment_{surface}_{suffix}');
    expect(scope).toContain('benefits_rd_scope_fragment_eng_{surface}_{suffix}');
  });
});
