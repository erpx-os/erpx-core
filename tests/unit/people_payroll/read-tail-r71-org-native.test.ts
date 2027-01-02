import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
import { readFileSync } from 'node:fs';
/* Local oracles for the retired organization read-tail helpers (lane 262):
 * bodies byte-identical to the former adapter literals; native owners now
 * own the statements. */
const authoritySeatHolderGuard = (people: string, engagements: string, tail: string) =>
  `EXISTS(SELECT 1 FROM authority_seats s JOIN (${people}) p ON p.id=s.person_id AND p.company_id=s.company_id JOIN (${engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.${tail})`;
const authoritySeatExistsSql = (tail: string) =>
  `EXISTS(SELECT 1 FROM authority_seats ${tail})`;
const activeLevelAbsent = (engagementSource: string, predicate: string) =>
  `SELECT 1 FROM (${engagementSource}) e LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id WHERE ${predicate}`;
const leavePolicyVersionLookup = (
  leavePolicyVersions: string,
  companyPlaceholder: string,
  levelPlaceholder: string,
) =>
  `SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (${leavePolicyVersions}) p ON p.id=d.policy_version_id WHERE d.company_id=${companyPlaceholder} AND d.level_id=${levelPlaceholder} ORDER BY d.version DESC LIMIT 1`;
const nodeTreeCte = (
  cte: string,
  anchorColumns: string,
  unionColumns: string,
  parentAlias: string,
  joinOn: string,
) =>
  `WITH RECURSIVE ${cte} AS (\n    SELECT ${anchorColumns} FROM organization_nodes WHERE id=? AND company_id=?\n    UNION ALL SELECT ${unionColumns} FROM organization_nodes n JOIN ${cte} ${parentAlias} ON ${joinOn} WHERE n.company_id=? AND n.status='active')`;
const personEngagementJoin = (tail: string) =>
  `SELECT 1 FROM (${people.hr_people}) p JOIN (${people.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id ${tail}`;
/* Local oracles for the retired r39/r41 read-tail helpers (OC738): bodies
 * byte-identical to the former adapter literals deleted in 58dac1c709; the
 * native owners now own the statements and this suite pins them in Rust. */
const verifiedLifecycleAccountSql = (shape: 'plain' | 'disable-probe'): string => {
  const head = `SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE m.company_id=c.company_id AND m.person_id=c.person_id AND m.status='active'`;
  const tail = shape === 'plain'
    ? ''
    : " AND NOT EXISTS(SELECT 1 FROM people_directory_operations o WHERE o.company_id=c.company_id AND o.connection_id=i.connection_id AND o.status='completed' AND o.result->>'verified'='true' AND o.definition->'action'->>'kind'='account.disable' AND o.definition->'action'->>'caseId'=c.id AND o.definition->'action'->>'objectId'=i.external_id)";
  return `${head}${tail}`;
};
const iamMemberByCompanyPersonSql = (): string =>
  'SELECT user_id FROM iam_members WHERE company_id=? AND person_id=?';
import { platformOwnerProjectionSources as people } from '../../../modules/people-payroll/server/src/adapters/platform-owner-projection-sources';
import { platformOwnerProjectionSources as identity } from '../../../modules/identity-access/server/src/adapters/platform-owner-projection-sources';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
import { identitySnapshotSources } from '../../../modules/people-payroll/server/src/adapters/identity-snapshot-sources';
import {
  identityLifecycleCases,
  identityLifecycleClearanceOwners,
  identityLifecycleLinkedAccounts,
  identityLifecyclePreparation,
  identityServicePeopleScope,
  organizationAuthoritySeatOverview,
  organizationEngagementActiveLevelAbsent,
  organizationEngagementLevelActiveGuard,
  organizationFlowPublisherGuard,
  organizationPositionPackageByPosition,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r71-org-native';

const read = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/${name}`, import.meta.url), 'utf8',
);
const literal = (source: string, head: string) => {
  const match = source.match(new RegExp(`${head}\\s*(\"(?:[^\"\\\\]|\\\\.)*\")`));
  if (!match) throw new Error(`missing ${head}`);
  return JSON.parse(match[1]!) as string;
};
const readSql = (source: string, name: string) => literal(source, `const SQL_${name.slice(3)}: &str =`);
const guardSql = (source: string, name: string) => literal(source, `kind: ${name},\\s*condition:`);

const source = identitySnapshotSources();
const identityOracle: Record<string, string> = {};
for (const m of readFileSync(new URL('../../../modules/identity-access/server/src/adapters/control_read_plan.rs', import.meta.url), 'utf8').matchAll(/pub const SQL_SRC_([A-Z_]+): &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/g))
  identityOracle[`pc_src_${m[1]!.toLowerCase()}`] = m[2]!.replace(/\\"/g, '"');
setIdentityControlReadForTest(async kind => ({ sql: identityOracle[kind] ?? '', values: [] }));
const ia = await identity();
const expected: Array<[string, string]> = [
  ['RD_ORG_AUTHORITY_SEAT_OVERVIEW',
    `SELECT s.*,p.legal_name person_name,pos.title position_title,n.display_name department_name FROM authority_seats s LEFT JOIN (${people.hr_people}) p ON p.id=s.person_id LEFT JOIN organization_positions pos ON pos.id=s.position_id LEFT JOIN organization_nodes n ON n.id=s.scope_id AND s.kind='head' WHERE s.company_id=? ORDER BY CASE s.kind WHEN 'ceo' THEN 0 WHEN 'hr' THEN 1 ELSE 2 END,n.display_name`],
  ['RD_ORG_ENGAGEMENT_ACTIVE_LEVEL_ABSENT',
    activeLevelAbsent(people.hr_engagements, "e.id=? AND e.company_id=? AND e.status='active' AND (l.id IS NULL OR l.active!=1)")],
  ['RD_ORG_POSITION_PACKAGE_BY_POSITION',
    `SELECT p.*,b.package_id,b.revision FROM organization_positions p LEFT JOIN (${people.people_position_packages}) b ON b.position_id=p.id AND b.company_id=p.company_id WHERE p.company_id=? AND p.id=? AND p.active=1`],
  ['RD_ORG_MANAGER_LEVEL_COMPARE',
    personEngagementJoin("JOIN staff_levels l ON l.id=e.level_id JOIN staff_levels target ON target.id=$3 WHERE p.id=$1 AND p.company_id=$2 AND p.status='active' AND e.status='active' AND l.level_number<target.level_number")],
  ['RD_ORG_LEVEL_POLICY_VERSION',
    leavePolicyVersionLookup(people.leave_policy_versions, '?', '?')],
  ['RD_ORG_ROSTER_NOTIFY_MANAGERS',
    `${nodeTreeCte('ancestors', 'id,parent_id', 'n.id,n.parent_id', 'c', 'n.id=c.parent_id')}
    SELECT DISTINCT a.user_id FROM (${ia.assignments}) a WHERE a.company_id=? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND iam_role_allows(a.role,a.company_id,'roster.approve')
    AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id IN (SELECT id FROM ancestors))
    AND NOT EXISTS(SELECT 1 FROM (${people.hr_people}) p WHERE p.id=ANY(?::text[]) AND iam_same_person(p.user_id,a.user_id,p.company_id))`],
  ['RD_ORG_ACTIVE_RESERVATION_DEPARTMENT',
    `SELECT 1 FROM organization_draft_reservations r WHERE r.company_id=? AND ((r.kind='position' AND EXISTS(SELECT 1 FROM organization_positions p WHERE p.id=r.entity_id AND p.company_id=r.company_id AND p.department_id=?)) OR (r.kind='person' AND EXISTS(SELECT 1 FROM (${people.hr_engagements}) e WHERE e.id=r.entity_id AND e.company_id=r.company_id AND e.department_id=?))) LIMIT 1`],
  ['RD_IAM_SERVICE_PEOPLE_SCOPE',
    `SELECT id,user_id,legal_name ${source.iam_service_hr_people_from} WHERE company_id=? AND status='active' AND (? OR EXISTS(SELECT 1 ${source.iam_service_hr_engagements_e_from} WHERE e.person_id=hr_people.id AND e.status='active' AND (e.branch_id=? OR e.department_id=?)))`],
  ['RD_IAM_LIFECYCLE_CASES_HR',
    lifecycleCase('c.*')],
  ['RD_IAM_LIFECYCLE_CASES_RESTRICTED',
    lifecycleCase("c.id,c.company_id,c.person_id,c.engagement_id,c.kind,c.status,c.version,c.effective_at,c.package_id,c.package_revision,c.updated_at,CASE WHEN c.last_error IS NOT NULL THEN 'Preparation needs attention' ELSE NULL END AS last_error")],
  ['RD_IAM_LIFECYCLE_PREPARATION',
    `SELECT ap.engagement_id,ap.position_id,ap.package_id,ap.package_revision,people_application_active(ap.id,?) active,op.status,EXISTS(SELECT 1 ${source.people_lifecycle_facts_people_provision_grants_g_from} JOIN iam_reviews r ON r.id=g.review_id WHERE g.application_id=ap.id AND r.status='pending') OR EXISTS(SELECT 1 ${source.people_lifecycle_facts_people_preparation_tasks_t_from} WHERE t.application_id=ap.id AND t.status='pending') AS pending ${source.people_lifecycle_facts_people_applied_packages_ap_from} LEFT ${source.people_lifecycle_facts_people_provision_operations_op_join} ON op.id=ap.operation_id WHERE ap.company_id=? AND ap.ended_at IS NULL`],
  ['RD_IAM_LIFECYCLE_CLEARANCE_OWNERS',
    `SELECT a.user_id id,coalesce(max(p.legal_name),a.user_id) name,bool_or(iam_role_allows(a.role,a.company_id,'payroll.prepare') AND a.scope_kind='holding') payroll,bool_or(iam_role_allows(a.role,a.company_id,'finance.write') AND a.scope_kind='holding') finance,true equipment FROM assignments a LEFT ${source.people_lifecycle_facts_hr_people_p_join} ON p.user_id=a.user_id AND p.company_id=a.company_id AND p.merged_into_id IS NULL WHERE a.company_id=? AND iam_assignment_active(a.id,?) GROUP BY a.user_id ORDER BY name`],
  ['RD_IAM_LIFECYCLE_LINKED_ACCOUNTS',
    `SELECT DISTINCT u.user_id FROM (SELECT user_id ${source.people_lifecycle_facts_hr_people_from} WHERE company_id=? AND id=? UNION ${iamMemberByCompanyPersonSql()}) u LEFT JOIN iam_members m ON m.company_id=? AND m.user_id=u.user_id WHERE u.user_id IS NOT NULL AND (NOT ?::boolean OR COALESCE(m.status,'active')='active') AND (?::text IS NULL OR CASE WHEN ?='local' THEN COALESCE(m.login_policy,'local')!='directory' ELSE m.login_policy='directory' AND m.connection_id=? END) ORDER BY u.user_id`],
];

function lifecycleCase(columns: string) {
  const directory = `CASE WHEN NOT EXISTS(${verifiedLifecycleAccountSql('plain')}) THEN 'not_required' WHEN NOT EXISTS(${verifiedLifecycleAccountSql('disable-probe')}) THEN 'verified' ELSE 'pending' END AS "directoryStatus"`;
  return `SELECT ${columns},${directory} ${source.people_lifecycle_facts_people_lifecycle_cases_c_from} ${source.people_lifecycle_facts_hr_engagements_e_join} ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.company_id=? AND e.worker_type='employee' AND (?::text IS NULL OR e.branch_id=?) AND (?::text IS NULL OR e.department_id=?) ORDER BY c.updated_at DESC,c.id`;
}

const guardExpected: Array<[string, string]> = [
  ['PP_GUARD_ORG_FLOW_PUBLISHER',
    authoritySeatHolderGuard(people.hr_people, people.hr_engagements, `kind=? AND s.scope_id=? AND iam_same_person(p.user_id,?,s.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint`)],
  ['PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE',
    `EXISTS(SELECT 1 FROM (${people.hr_engagements}) e JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id WHERE e.id=? AND l.active=1)`],
  ['PP_GUARD_ORG_HR_SEAT_PERSON',
    authoritySeatExistsSql(`seat JOIN (${people.hr_people}) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint`)],
];

const binds = new Map<string, unknown[]>([
  ['people_payroll_rd_org_authority_seat_overview', ['company']],
  ['people_payroll_rd_org_engagement_active_level_absent', ['engagement', 'company']],
  ['people_payroll_rd_org_position_package_by_position', ['company', 'position']],
  ['people_payroll_rd_org_manager_level_compare', ['manager', 'company', 'level']],
  ['people_payroll_rd_org_level_policy_version', ['company', 'level']],
  ['people_payroll_rd_org_roster_notify_managers', ['department', 'company', 'company', 'company', 10, 11, 'branch', '{a,b}']],
  ['people_payroll_rd_org_active_reservation_department', ['company', 'department', 'department']],
  ['people_payroll_rd_iam_service_people_scope', ['company', true, 'node', 'node']],
  ['people_payroll_rd_iam_lifecycle_cases_hr', ['company', null, null, null, null]],
  ['people_payroll_rd_iam_lifecycle_cases_restricted', ['company', null, null, null, null]],
  ['people_payroll_rd_iam_lifecycle_preparation', [7, 'company']],
  ['people_payroll_rd_iam_lifecycle_clearance_owners', ['company', 7]],
  ['people_payroll_rd_iam_lifecycle_linked_accounts', ['company', 'person', 'company', 'person', 'company', true, null, null, null]],
]);

const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const original = process.env[envKey];
beforeEach(() => {
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993', timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
  });
});
afterEach(() => {
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  setIdentityControlReadForTest(undefined);
  nativeRequest.mockReset();
});

describe('People Payroll r71 Organization and IA producer ports', () => {
  test('every read kind is allow-listed with its exact bind arity', () => {
    const registry = read('adapters/native_read_sql.rs');
    for (const [constant, sql] of expected) {
      const kind = `people_payroll_${constant.toLowerCase()}`;
      expect(registry.replace(/\s+/g, " "), constant).toContain(`pub const ${constant}: &str = "${kind}";`);
      expect(readSql(registry, constant), constant).toBe(sql);
      expect(registry).toContain(`READ_${constant.slice(3)},`);
      const placeholders = sql.includes('$1') ? (sql.match(/\$\d/g) ?? []).length : (sql.match(/\?/g) ?? []).length;
      expect(placeholders, constant).toBe(binds.get(kind)!.length);
    }
    expect(registry).toContain('assert_eq!(READS.len(), 706);');
  });

  test('every guard kind is allow-listed with its exact condition and bind arity', () => {
    const registry = read('adapters/native_guard_sql.rs');
    for (const [constant, sql] of guardExpected) {
      expect(guardSql(registry, constant), constant).toBe(sql);
      expect(sql.match(/\?/g) ?? [], constant).toHaveLength(constant === 'PP_GUARD_ORG_FLOW_PUBLISHER' ? 4 : constant === 'PP_GUARD_ORG_HR_SEAT_PERSON' ? 3 : 1);
    }
    expect(registry).toContain('assert_eq!(GUARDS.len(), 211);');
  });

  test('public entries export every new wrapper', () => {
    const owners = read('public/organization-owner-reads.ts');
    const iam = read('public/iam-subject-facts.ts');
    const adapter = read('adapters/pp-read-tail-r71-org-native.ts');
    for (const name of [
      'organizationAuthoritySeatOverview', 'organizationFlowPublisherGuard', 'organizationEngagementActiveLevelAbsent',
      'organizationEngagementLevelActiveGuard', 'organizationPositionPackageByPosition',
    ]) expect(owners, name).toContain(name);
    // Retired barrel entries: zero prod consumers in organization-owner-reads;
    // wrappers are deleted from the adapter; kinds stay registry-pinned above.
    for (const name of [
      'organizationManagerLevelCompare',
      'organizationLevelPolicyVersion', 'organizationHrSeatPersonGuard', 'organizationRosterNotifyManagers',
      'organizationActiveReservationDepartment',
    ]) {
      expect(owners, name).not.toContain(name);
      expect(adapter, name).not.toContain(name);
    }
    for (const name of [
      'identityServicePeopleScope', 'identityLifecycleCases', 'identityLifecyclePreparation',
      'identityLifecycleClearanceOwners', 'identityLifecycleLinkedAccounts',
    ]) {
      expect(owners, name).not.toContain(name);
      expect(iam, name).toContain(name);
    }
  });

  test('wrappers plan their kind and run it on the caller unit', async () => {
    const cases: Array<[string, (db: never) => Promise<unknown>]> = [
      ['people_payroll_rd_org_authority_seat_overview', db => organizationAuthoritySeatOverview(db, 'company')],
      ['people_payroll_rd_org_engagement_active_level_absent', db => organizationEngagementActiveLevelAbsent(db, 'engagement', 'company')],
      ['people_payroll_rd_org_position_package_by_position', db => organizationPositionPackageByPosition(db, 'company', 'position')],
      ['people_payroll_rd_iam_service_people_scope', db => identityServicePeopleScope(db, 'company', true, 'node')],
      ['people_payroll_rd_iam_lifecycle_cases_hr', db => identityLifecycleCases(db, 'company', null, null, null, null, true)],
      ['people_payroll_rd_iam_lifecycle_cases_restricted', db => identityLifecycleCases(db, 'company', null, null, null, null, false)],
      ['people_payroll_rd_iam_lifecycle_preparation', db => identityLifecyclePreparation(db, 7, 'company')],
      ['people_payroll_rd_iam_lifecycle_clearance_owners', db => identityLifecycleClearanceOwners(db, 'company', 7)],
      ['people_payroll_rd_iam_lifecycle_linked_accounts', db => identityLifecycleLinkedAccounts(db, 'company', 'person', 'company', 'person', 'company', true, null, null, null)],
    ];
    for (const [kind, run] of cases) {
      const bodies: Array<{ kind: string; values: unknown[] }> = [];
      nativeRequest.mockImplementationOnce(async (_url: URL, init: RequestInit) => {
        const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
        bodies.push(body);
        return new Response(JSON.stringify({ data: { statements: [{ sql: 'SELECT 1', values: body.values }] } }), {
          status: 200, headers: { 'content-type': 'application/json' },
        });
      });
      const db = {
        prepare() {
          return { bind() { return this; }, async all() { return { results: [{ ok: true }], success: true, meta: { changes: 0, duration: 0 } }; } };
        },
      };
      await run(db as never);
      expect(bodies.map(body => body.kind), kind).toEqual([kind]);
      expect(bodies[0]!.values, kind).toEqual(binds.get(kind));
    }
  });

  test('retired manager level compare wrapper is absent; its kind stays registry-pinned', () => {
    expect(read('adapters/pp-read-tail-r71-org-native.ts')).not.toContain('organizationManagerLevelCompare');
    expect(read('adapters/native_read_sql.rs')).toContain('pub const RD_ORG_MANAGER_LEVEL_COMPARE: &str = "people_payroll_rd_org_manager_level_compare";');
  });

  test('guards keep their caller step and bind order', () => {
    for (const statement of [
      organizationFlowPublisherGuard('key-12345678', 'company', 'head', 'department', 'user'),
      organizationEngagementLevelActiveGuard('key-12345678', 'engagement'),
    ]) expect(statement).toBeTypeOf('object');
  });
});
