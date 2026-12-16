import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
import { readFileSync } from 'node:fs';
import {
  identityPersonCompanyUser,
  organizationChannelMemberIds,
  organizationDepartmentPowerKinds,
  organizationDirectoryPerson,
  organizationLeaveDefaultCatalog,
  organizationLevelPolicy,
  organizationPayrollPeopleRows,
  organizationPositionPackagesByPackage,
  organizationPositionPackagesByPosition,
  organizationRosterEscalationDepartments,
  verifiedProvisioningUsers,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r70-org-native';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/${name}`, import.meta.url), 'utf8',
);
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
  nativeRequest.mockReset();
});

const reads: Array<[string, string, number]> = [
  ['RD_ORG_DEPARTMENT_POWER_KINDS', 'people_payroll_rd_org_department_power_kinds', 4],
  ['RD_ORG_AUTHORITY_PEOPLE', 'people_payroll_rd_org_authority_people', 2],
  ['RD_ORG_CHANNEL_MEMBER', 'people_payroll_rd_org_channel_member', 2],
  ['RD_ORG_ACTIVE_ENGAGEMENT_DEPARTMENT', 'people_payroll_rd_org_active_engagement_department', 2],
  ['RD_ORG_ACTIVE_ENGAGEMENT_COUNT_SCOPE', 'people_payroll_rd_org_active_engagement_count_scope', 3],
  ['RD_ORG_PAYROLL_PEOPLE_ROWS', 'people_payroll_rd_org_payroll_people_rows', 10],
  ['RD_ORG_DIRECTORY_PERSON', 'people_payroll_rd_org_directory_person', 10],
  ['RD_ORG_POSITION_PACKAGES_BY_PACKAGE', 'people_payroll_rd_org_position_packages_by_package', 2],
  ['RD_ORG_POSITION_PACKAGES_BY_POSITION', 'people_payroll_rd_org_position_packages_by_position', 1],
  ['RD_ORG_MANAGER_LEVEL_PROBE', 'people_payroll_rd_org_manager_level_probe', 2],
  ['RD_ORG_LEVEL_POLICY', 'people_payroll_rd_org_level_policy', 2],
  ['RD_ORG_ROSTER_ESCALATION_DEPARTMENTS', 'people_payroll_rd_org_roster_escalation_departments', 0],
  ['RD_ORG_LEAVE_DEFAULT_CATALOG', 'people_payroll_rd_org_leave_default_catalog', 1],
  ['RD_IAM_PERSON_COMPANY_USER', 'people_payroll_rd_iam_person_company_user', 3],
  ['RD_TECH_VERIFIED_USERS', 'people_payroll_rd_tech_verified_users', 7],
];
const guards: Array<[string, string, number]> = [
  ['PP_GUARD_ORG_AUTHORITY_HOLDER', 'pp_guard_org_authority_holder', 4],
  ['PP_GUARD_ORG_HR_APPOINTMENT_USER', 'pp_guard_org_hr_appointment_user', 4],
  ['PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT', 'pp_guard_org_active_level_engagement', 1],
  ['PP_GUARD_ORG_PERSON_ACTIVE_LEVEL', 'pp_guard_org_person_active_level', 1],
];

describe('People Payroll r70 Organization producer ports', () => {
  test('every new read kind is allow-listed with its exact bind arity', () => {
    const registry = src('adapters/native_read_sql.rs');
    for (const [constant, kind, binds] of reads) {
      expect(registry, constant).toContain(`pub const ${constant}: &str = "${kind}";`);
      const start = registry.indexOf(`kind: ${constant},`);
      expect(start, constant).toBeGreaterThan(-1);
      expect(registry.slice(start, start + 6000), constant).toContain(`bind_count: ${binds},`);
      expect(registry).toContain(`READ_${constant.slice(3)},`);
    }
    expect(registry).toContain('assert_eq!(READS.len(), 702);');
  });

  test('every new guard kind is allow-listed with its exact bind arity', () => {
    const registry = src('adapters/native_guard_sql.rs');
    for (const [constant, kind, binds] of guards) {
      expect(registry, constant).toContain(`pub const ${constant}: &str = "${kind}";`);
      const start = registry.indexOf(`kind: ${constant},`);
      expect(start, constant).toBeGreaterThan(-1);
      expect(registry.slice(start, start + 6000), constant).toContain(`bind_count: ${binds},`);
    }
    expect(registry).toContain('assert_eq!(GUARDS.len(), 208);');
  });

  test('public wrappers exist for every prerequisite plus the two existing kinds', () => {
    const published = src('public/organization-owner-reads.ts');
    const adapter = src('adapters/pp-read-tail-r70-org-native.ts');
    for (const name of [
      'organizationDepartmentPowerKinds', 'organizationChannelMemberIds',
      'organizationPayrollPeopleRows', 'organizationDirectoryPerson', 'organizationPositionPackagesByPackage',
      'organizationPositionPackagesByPosition', 'organizationLevelPolicy',
      'organizationRosterEscalationDepartments', 'organizationLeaveDefaultCatalog',
      'organizationAuthorityHolderGuard',
      'organizationActiveLevelEngagementGuard', 'organizationPersonActiveLevelGuard', 'identityPersonCompanyUser',
      'verifiedProvisioningUsers',
    ]) expect(published, name).toContain(name);
    // Retired barrel entries: zero prod consumers; wrappers are deleted from
    // the adapter and their kinds stay pinned in the Rust registry above.
    for (const name of [
      'organizationAuthorityPeople', 'organizationActiveEngagementDepartment', 'organizationActiveEngagementCountScope',
      'organizationManagerLevelProbe',
      'organizationPayrollRecommendedLeave', 'organizationLifecyclePriorPolicy',
    ]) {
      expect(published, name).not.toContain(name);
      expect(adapter, name).not.toContain(name);
    }
    // Deleted with verified Rust successor in native_guard_sql.rs
    // (PP_GUARD_ORG_HR_APPOINTMENT_USER registry pin above); absence pin here.
    expect(adapter, 'organizationHrAppointmentUserGuard').not.toContain('organizationHrAppointmentUserGuard');
  });

  test('wrappers plan their kind and run the returned statement on the caller unit', async () => {
    const cases: Array<[string, (db: never) => Promise<unknown>]> = [
      ['people_payroll_rd_org_department_power_kinds', db => organizationDepartmentPowerKinds(db, 'company', 'company', 'person', 1)],
      ['people_payroll_rd_org_channel_member', db => organizationChannelMemberIds(db, 'company', 'user')],
      ['people_payroll_rd_org_payroll_people_rows', db => organizationPayrollPeopleRows(db, 'company', null, null, null, null, null, null, null, null, null)],
      ['people_payroll_rd_org_directory_person', db => organizationDirectoryPerson(db, null, null, 'person', 'company', null, null, null, null, null, null)],
      ['people_payroll_rd_org_position_packages_by_package', db => organizationPositionPackagesByPackage(db, 'company', 'package')],
      ['people_payroll_rd_org_position_packages_by_position', db => organizationPositionPackagesByPosition(db, 'company')],
      ['people_payroll_rd_org_level_policy', db => organizationLevelPolicy(db, 'company', 'level')],
      ['people_payroll_rd_org_roster_escalation_departments', db => organizationRosterEscalationDepartments(db)],
      ['people_payroll_rd_org_leave_default_catalog', db => organizationLeaveDefaultCatalog(db, 'company')],
      ['people_payroll_rd_iam_person_company_user', db => identityPersonCompanyUser(db, 'person', 'company', 'user')],
      ['people_payroll_rd_tech_verified_users', db => verifiedProvisioningUsers(db, 'company', 'person', 'local', 'connection')],
    ];
    for (const [kind, run] of cases) {
      const bodies: string[] = [];
      nativeRequest.mockImplementationOnce(async (_url: URL, init: RequestInit) => {
        bodies.push(String(JSON.parse(String(init.body)).kind));
        return new Response(JSON.stringify({ data: { statements: [{ sql: 'SELECT 1', values: [] }] } }), {
          status: 200, headers: { 'content-type': 'application/json' },
        });
      });
      const db = {
        prepare() {
          return { bind() { return this; }, async all() { return { results: [{ ok: true }], success: true, meta: { changes: 0, duration: 0 } }; } };
        },
      };
      await run(db as never);
      expect(bodies, kind).toEqual([kind]);
    }
  });
});

describe('People Payroll organization draft lifecycle cases read', () => {
  test('registers the exact read and delegates the adapter', async () => {
    const registry = src('adapters/native_read_sql.rs');
    expect(registry).toContain('pub const RD_ORGANIZATION_DRAFT_LIFECYCLE_CASES: &str = "people_payroll_rd_organization_draft_lifecycle_cases";');
    expect(registry).toContain("SELECT id,engagement_id,person_id,workflow,status,version,definition FROM people_lifecycle_cases WHERE company_id=? AND status IN ('draft','waiting_it','pending_review','scheduled')");
    expect(registry).toContain('READ_ORGANIZATION_DRAFT_LIFECYCLE_CASES,');
    const bridge = src('adapters/native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_ORGANIZATION_DRAFT_LIFECYCLE_CASES = '");
    const adapter = src('adapters/organization-draft-facts.ts');
    expect(adapter).toContain('nativePeoplePayrollReadAll<');
    expect(adapter).toContain('people_payroll_rd_organization_draft_lifecycle_cases');
    expect(adapter).not.toContain('db.prepare("SELECT id,engagement_id,person_id,workflow');
  });
});

describe('People Payroll placement current employees read', () => {
  test('registers the exact read and delegates the repository port', async () => {
    const registry = src('adapters/native_read_sql.rs');
    expect(registry).toContain('pub const RD_PLACEMENT_CURRENT_EMPLOYEES: &str = "people_payroll_rd_placement_current_employees";');
    expect(registry).toContain("SELECT e.id engagement_id,e.person_id,e.status,e.position_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.company_id=? AND e.status!='ended' AND p.status!='archived' AND p.merged_into_id IS NULL");
    expect(registry).toContain('READ_PLACEMENT_CURRENT_EMPLOYEES,');
    const bridge = src('adapters/native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_PLACEMENT_CURRENT_EMPLOYEES = '");
    const adapter = src('adapters/people-placement-batch.ts');
    expect(adapter).toContain('nativePeoplePayrollReadAll<');
    expect(adapter).toContain('people_payroll_rd_placement_current_employees');
    expect(adapter).not.toContain('database.prepare("SELECT e.id engagement_id');
  });
});

describe('People Payroll people access read', () => {
  test('registers the exact read and delegates the application port', async () => {
    const registry = src('adapters/native_read_sql.rs');
    expect(registry).toContain('pub const RD_PEOPLE_ACCESS_PEOPLE: &str = "people_payroll_rd_people_access_people";');
    expect(registry).toContain("SELECT p.id,p.user_id,p.legal_name,p.email,p.status,e.branch_id,e.department_id FROM hr_people p LEFT JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status IN ('active','onboarding','suspended') WHERE p.company_id=? AND p.merged_into_id IS NULL");
    expect(registry).toContain('READ_PEOPLE_ACCESS_PEOPLE,');
    const bridge = src('adapters/native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_PEOPLE_ACCESS_PEOPLE = '");
    const adapter = src('adapters/people-access.ts');
    expect(adapter).toContain('nativePeoplePayrollReadAll<');
    expect(adapter).toContain('people_payroll_rd_people_access_people');
    expect(adapter).not.toContain('db().prepare("SELECT p.id,p.user_id');
  });
});

