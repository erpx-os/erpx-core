import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

const pp = vi.hoisted(() => ({
  organizationAuthorityActorPerson: vi.fn(async () => 'actor'),
  organizationAuthorityAppointee: vi.fn(async () => 'user'),
  organizationAuthoritySelectorPerson: vi.fn(async () => 'selector'),
  organizationAuthorityHolderGuard: vi.fn(() => ({ __nativeWrite: true, withContext: () => ({ run: async () => ({ results: [] }) }) })),
  stageOrganizationSelfCeo: vi.fn(() => ({})),
  organizationDepartmentPowerKinds: vi.fn(async () => []),
  organizationDirectoryPerson: vi.fn(async () => null),
  organizationPersonActiveLevelGuard: vi.fn(() => ({ __nativeWrite: true })),
  organizationPositionPackagesByPackage: vi.fn(async () => ({ results: [] })),
  organizationPositionPackagesByPosition: vi.fn(async () => ({ results: [] })),
  organizationLevelPolicy: vi.fn(async () => null),
  organizationPayrollPeopleRows: vi.fn(async () => ({ results: [] })),
  organizationActiveLevelEngagementGuard: vi.fn(() => ({ __nativeWrite: true })),
  organizationRosterEscalationDepartments: vi.fn(async () => ({ results: [] })),
  organizationLeaveDefaultCatalog: vi.fn(async () => ({ results: [] })),
  organizationChannelMemberIds: vi.fn(async () => []),
}));
vi.mock('@erpx/people-payroll-server/public/organization-authority-people', () => pp);

import { nativeDepartmentReadPorts } from '../../../modules/organization/server/src/adapters/department-authority-reads';
import { payrollOrganizationFacts } from '../../../modules/organization/server/src/adapters/payroll-owner-facts';
import { peopleDirectoryOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-directory-facts';
import { peopleLifecycleOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-lifecycle-facts';
import { rosterOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-roster-facts';
import { defaultCatalog } from '../../../modules/organization/server/src/adapters/staff-defaults';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const fake = {} as never;
const actor = { companyId: 'company', userId: 'user', assignmentId: 'assignment', branchId: null, departmentId: null, iam: { permissions: [] } } as never;

describe('Organization r70 People Payroll producer consumers', () => {
  test('department power and holder guards delegate with unchanged binds', async () => {
    const ports = nativeDepartmentReadPorts(fake, actor);
    await ports.currentPowerKinds('person', 42);
    expect(pp.organizationDepartmentPowerKinds).toHaveBeenCalledWith(fake, 'company', 'company', 'person', 42);

    const source = read('department-authority.ts');
    expect(source).toContain('organizationAuthorityHolderGuard(key,actor.companyId,actor.companyId,power,actor.userId)');
    expect(source).toContain('.withContext({db,companyId:actor.companyId,now:Date.now()})');
    expect(source).not.toContain('"appointment-power"');
  });

  test('payroll rows and active-level guard delegate with unchanged binds', async () => {
    const facts = payrollOrganizationFacts(fake);
    await facts.readListPeopleRows('company', 'branch', 'branch2', 'department', 'department2', 'v1', 'v2', 'v3', 'v4', 'v5');
    expect(pp.organizationPayrollPeopleRows).toHaveBeenCalledWith(
      fake, 'company', 'branch', 'branch2', 'department', 'department2', 'v1', 'v2', 'v3', 'v4', 'v5',
    );
    facts.guard36('command-key', 'active-level', 'engagement');
    expect(pp.organizationActiveLevelEngagementGuard).toHaveBeenCalledWith('command-key', 'engagement');
  });

  test('directory person and person active-level guard delegate with unchanged binds', async () => {
    const facts = peopleDirectoryOrganizationFacts(fake);
    await facts.readDirectoryPersonPerson('v1', 'v2', 'person', 'company', 'v3', 'v4', 'branch', 'branch2', 'department', 'department2');
    expect(pp.organizationDirectoryPerson).toHaveBeenCalledWith(
      fake, 'v1', 'v2', 'person', 'company', 'v3', 'v4', 'branch', 'branch2', 'department', 'department2',
    );
    facts.guard27('command-key', 'active-level', 'person');
    expect(pp.organizationPersonActiveLevelGuard).toHaveBeenCalledWith('command-key', 'person');
  });

  test('position packages and level policy delegate with unchanged binds', async () => {
    const facts = peopleLifecycleOrganizationFacts(fake);
    await facts.readPeopleLifecycleDataPositions('company');
    expect(pp.organizationPositionPackagesByPosition).toHaveBeenCalledWith(fake, 'company');
    await facts.readPackageImpactPositions('company', 'package');
    expect(pp.organizationPositionPackagesByPackage).toHaveBeenCalledWith(fake, 'company', 'package');
    await facts.readPreviewLifecycleRecommendedLeave('company', 'level');
    expect(pp.organizationLevelPolicy).toHaveBeenCalledWith(fake, 'company', 'level');
  });

  test('roster escalation, leave catalog and channel membership delegate on the caller unit', async () => {
    await rosterOrganizationFacts(fake).readEscalateRosterCoverage();
    expect(pp.organizationRosterEscalationDepartments).toHaveBeenCalledWith(fake);
    await defaultCatalog(fake, actor);
    expect(pp.organizationLeaveDefaultCatalog).toHaveBeenCalledWith(fake, 'company');

    const organization = read('organization.ts');
    expect(organization).toContain('organizationChannelMemberIds(db,actor.companyId,actor.userId)');
    expect(organization).not.toContain('organizationMemberSql');
  });

  test('retired local cross-owner fragments are gone from the consumer sources', () => {
    expect(read('department-authority-reads.ts')).not.toContain('SELECT DISTINCT s.kind FROM authority_seats s JOIN');
    expect(read('payroll-owner-facts.ts')).not.toContain('SELECT p.id,p.user_id,p.legal_name');
    expect(read('people-directory-facts.ts')).not.toContain('SELECT p.*,e.id AS engagement_id');
    expect(read('people-lifecycle-facts.ts')).not.toContain('SELECT l.name level_name');
    expect(read('people-lifecycle-facts.ts')).not.toContain('positionPackageProjectionSql(');
    expect(read('people-roster-facts.ts')).not.toContain('SELECT DISTINCT e.company_id,e.department_id');
    expect(read('staff-defaults.ts')).not.toContain('SELECT d.level_id,d.version,d.policy_version_id');
  });
});
