import {createHash} from 'node:crypto';
import {readdirSync,readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {describe,expect,it,vi} from 'vitest';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';

// The retired owner-local readers build no SQL of their own. Mock the native
// transport and assert the exact typed kind and positional values they send.
const one = vi.hoisted(() => vi.fn(async (_db: unknown, _companyId: string, _kind: string, _values: unknown[]) => null as unknown));
const all = vi.hoisted(() => vi.fn(async (_db: unknown, _companyId: string, _kind: string, _values: unknown[]) => [] as unknown[]));
const execute = vi.hoisted(() => vi.fn(async (_companyId: string, _kind: string, _values: unknown[], _key: string) => ({kind: _kind, rows: 0})));
const unboundAll = vi.hoisted(() => vi.fn(async (_db: unknown, _kind: string, _values: unknown[]) => [] as unknown[]));
const unboundOne = vi.hoisted(() => vi.fn(async (_db: unknown, _kind: string, _values: unknown[]) => null as unknown));
const lock = vi.hoisted(() => vi.fn(async (_db: unknown, _companyId: string, _kind: string, _values: unknown[]) => ({
  bind() { return this; },
  async first() { return null; },
  async all() { return {results: [], success: true, meta: {changes: 0, duration: 0}}; },
  async run() { return {results: [], success: true, meta: {changes: 0, duration: 0}}; },
  async raw() { return []; },
})));
const laneMarketLevels = vi.hoisted(() => vi.fn(async (_target: unknown, _companyId: string) => [] as unknown[]));
vi.mock('../../../modules/organization/server/src/adapters/native-organization-owner-write', () => ({
  nativeOrgOne: one,
  nativeOrgAll: all,
  nativeOrgExecute: execute,
  nativeOrgLock: lock,
  nativeOrgUnboundAll: unboundAll,
  nativeOrgUnboundOne: unboundOne,
}));
vi.mock('../../../modules/organization/server/src/adapters/native-lane-24/client', () => ({
  nativeLane24MarketLevels: laneMarketLevels,
}));
const {activeDepartmentFact} = await import('@erpx/organization-server/adapters/profile-facts');
const {workReportOrganizationFacts} = await import('@erpx/organization-server/public/work-report-facts');
const {activeSpendingPosition} = await import('@erpx/organization-server/adapters/spending-position');
const {pmsRolloutOrganizationFacts} = await import('@erpx/organization-server/adapters/pms-rollout-facts');
const {calendarAccessOrganizationFacts} = await import('@erpx/organization-server/adapters/calendar-access-facts');

function db(): SqlDatabase {
  return {prepare: vi.fn(() => {throw new Error('owner-local reader must not build local SQL');})} as unknown as SqlDatabase;
}

const retiredAdapter = (name: string) => { try { return readFileSync(resolve(__dirname, '../../../modules/organization/server/src/adapters', name), 'utf8'); } catch { return ''; } };
const retiredPublic = (name: string) => { try { return readFileSync(resolve(__dirname, '../../../modules/organization/server/src/public', name), 'utf8'); } catch { return ''; } };

describe('Organization owner-local read tail', () => {
  it('retired: the acceptance result projection TS producer is absent', () => {
    expect(retiredAdapter('company-acceptance-result-projection.ts')).toBe('');
    expect(retiredPublic('company-acceptance-result-projection.ts')).toBe('');
    expect(retiredAdapter('company-acceptance-result-projection.ts')).not.toContain('companyAcceptanceResultProjection');
  });

  it('reduces the active-department fact from a typed single-row owner read', async () => {
    one.mockClear();
    const handle = db();
    one.mockResolvedValueOnce({one: 1} as never);
    await expect(activeDepartmentFact(handle, 'company', 'department')).resolves.toBe(true);
    one.mockResolvedValueOnce(null as never);
    await expect(activeDepartmentFact(handle, 'company', 'department')).resolves.toBe(false);
    expect(one).toHaveBeenCalledWith(handle, 'company', 'profile_active_department', ['department', 'company']);
  });

  it('retired: the public-form receiving branch TS producer is absent', () => {
    expect(retiredAdapter('public-marketing-receiving-branch.ts')).toBe('');
    expect(retiredPublic('public-marketing-receiving-branch.ts')).toBe('');
    expect(retiredAdapter('public-marketing-receiving-branch.ts')).not.toContain('publicMarketingReceivingBranch');
  });

  it('reads work-report nodes by typed kind and keeps the retained results shape', async () => {
    all.mockClear();
    const handle = db();
    const rows = [{id: 'node', display_name: 'Node'}] as never[];
    all.mockResolvedValueOnce(rows);
    await expect(workReportOrganizationFacts(handle).nodes('company')).resolves.toEqual({results: rows});
    expect(all).toHaveBeenCalledWith(handle, 'company', 'work_report_organization_nodes', ['company']);
  });

  it('reduces the active-spending-position fact from a typed single-row owner read', async () => {
    one.mockClear();
    const handle = db();
    one.mockResolvedValueOnce({one: 1} as never);
    await expect(activeSpendingPosition(handle, 'company', 'position')).resolves.toBe(true);
    one.mockResolvedValueOnce(null as never);
    await expect(activeSpendingPosition(handle, 'company', 'position')).resolves.toBe(false);
    expect(one).toHaveBeenCalledWith(handle, 'company', 'spending_active_position', ['position', 'company']);
  });

  it('reduces the PMS rollout active-branch fact from a typed single-row owner read', async () => {
    one.mockClear();
    const handle = db();
    const row = {'1': 1} as never;
    one.mockResolvedValueOnce(row);
    await expect(pmsRolloutOrganizationFacts(handle).organization('company')).resolves.toBe(row);
    one.mockResolvedValueOnce(null as never);
    await expect(pmsRolloutOrganizationFacts(handle).organization('company')).resolves.toBeNull();
    expect(one).toHaveBeenCalledWith(handle, 'company', 'pms_rollout_active_branch', ['company']);
  });

  it('reads calendar-access organization nodes by typed kind and keeps the row-list shape', async () => {
    all.mockClear();
    const handle = db();
    const rows = [{id: 'node', parentId: null, name: 'Node', kind: 'branch', branchId: null}] as never[];
    all.mockResolvedValueOnce(rows);
    await expect(calendarAccessOrganizationFacts(handle).organizationNodes('company')).resolves.toBe(rows);
    expect(all).toHaveBeenCalledWith(handle, 'company', 'calendar_access_organization_nodes', ['company']);
  });

  it('shares one canonical projection source across the owner projection maps', async () => {
    const {ORG_NODES_SOURCE,ORG_POSITIONS_SOURCE} = await import('../../../modules/organization/server/src/adapters/org-sources');
    const {finalRootOwnerProjectionSources} = await import('@erpx/organization-server/adapters/final-root-owner-projection-sources');
    const {hospitalityOwnerProjectionSources} = await import('@erpx/organization-server/adapters/hospitality-owner-projection-sources');
    const {platformOwnerProjectionSources} = await import('@erpx/organization-server/adapters/platform-owner-projection-sources');
    for (const map of [finalRootOwnerProjectionSources, hospitalityOwnerProjectionSources, platformOwnerProjectionSources])
      expect(map.organization_nodes).toBe(ORG_NODES_SOURCE);
    for (const map of [finalRootOwnerProjectionSources, hospitalityOwnerProjectionSources])
      expect(map.organization_positions).toBe(ORG_POSITIONS_SOURCE);
    expect(ORG_NODES_SOURCE).toContain('FROM organization_nodes');
    expect(ORG_POSITIONS_SOURCE).toContain('FROM organization_positions');
  });

  it('reads the beta invitation branch Company by the unbound owner kind; beta-management TS sources retired', async () => {
    const {betaInvitationSources} = await import('@erpx/organization-server/adapters/beta-invitation-sources');
    unboundOne.mockClear();
    unboundOne.mockResolvedValue({company_id: 'company'} as never);
    const handle = db();
    await expect(betaInvitationSources(handle).invitationBranch('branch')).resolves.toEqual({company_id: 'company'});
    expect(unboundOne.mock.calls).toEqual([
      [handle, 'org_read_system_branch_company', ['branch']],
    ]);
    expect(handle.prepare).not.toHaveBeenCalled();
    expect(retiredAdapter('beta-management-sources.ts')).toBe('');
    expect(retiredPublic('beta-management-sources.ts')).toBe('');
    expect(retiredAdapter('beta-management-sources.ts')).not.toContain('betaManagementOrganizationSources');
  });

  it('routes the Company display-name read through one native owner kind across the PMS/POS owner facts', async () => {
    const {pmsHospitalitySetupOrganizationFacts} = await import('@erpx/organization-server/adapters/pms-hospitality-setup-facts');
    const {posCoreOrganizationFacts} = await import('@erpx/organization-server/adapters/pos-core-facts');
    const {PosReadOrganizationFacts} = await import('@erpx/organization-server/adapters/pos-facts');
    one.mockClear();
    const handle = db();
    one.mockResolvedValue({display_name: 'Acme'} as never);
    await expect(pmsHospitalitySetupOrganizationFacts(handle).companyName({company: 'company'})).resolves.toEqual({display_name: 'Acme'});
    await expect(posCoreOrganizationFacts(handle).readOrganizationNodes2({company: 'company'})).resolves.toEqual({display_name: 'Acme'});
    await expect(PosReadOrganizationFacts(handle).readOrganizationNodes1({company: 'company'})).resolves.toEqual({display_name: 'Acme'});
    expect(one.mock.calls).toEqual([
      [handle, 'company', 'org_read_node_display_name', ['company']],
      [handle, 'company', 'org_read_node_display_name', ['company']],
      [handle, 'company', 'org_read_node_display_name', ['company']],
    ]);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('routes both Company display-name reads through one native owner kind', async () => {
    const {financeSalesCompanyName} = await import('@erpx/organization-server/adapters/finance-sales-company');
    const {companySource} = await import('@erpx/organization-server/adapters/payroll-payslip-company');
    one.mockClear();
    const handle = db();
    one.mockResolvedValueOnce({display_name: 'Acme'} as never);
    await expect(financeSalesCompanyName(handle, 'company')).resolves.toBe('Acme');
    one.mockResolvedValueOnce({display_name: 'Acme'} as never);
    await expect(companySource(handle).company('company')).resolves.toEqual({display_name: 'Acme'});
    expect(one.mock.calls).toEqual([
      [handle, 'company', 'org_read_company_display_name', ['company']],
      [handle, 'company', 'org_read_company_display_name', ['company']],
    ]);
    expect(handle.prepare).not.toHaveBeenCalled();
    one.mockResolvedValueOnce(null as never);
    await expect(financeSalesCompanyName(handle, 'company')).resolves.toBe('company');
  });

  it('shares one canonical authority-seats projection fragment across the IAM and workflow consumers', async () => {
    const {identityVerifiedContextProjections} = await import('@erpx/organization-server/adapters/identity-access-verified-context-projections');
    const projections = identityVerifiedContextProjections();
    expect(projections.iam_store_authority_seats_s_from).toBe(projections.workflow_approvals_facts_authority_seats_s_from);
    expect(projections.iam_store_authority_seats_s_from).toBe('FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s');
  });

  it('shares one canonical active-branch source across the collaboration home and beta readers', async () => {
    const {collaborationHomeSources} = await import('@erpx/organization-server/adapters/collaboration-home-sources');
    const {betaManagementFacts} = await import('@erpx/organization-server/adapters/beta-management-facts');
    all.mockClear();
    const rows = [{id: 'branch', display_name: 'Branch'}] as never[];
    all.mockResolvedValueOnce(rows);
    const handle = db();
    await expect(collaborationHomeSources(handle).branches('company', 'branch', 'branch')).resolves.toEqual({results: rows});
    expect(all).toHaveBeenCalledWith(handle, 'company', 'org_read_active_branches', ['company', 'branch', 'branch']);
    all.mockResolvedValueOnce(rows);
    await expect(betaManagementFacts(handle).branches('company', 'branch', 'branch')).resolves.toEqual(rows);
    expect(all).toHaveBeenLastCalledWith(handle, 'company', 'org_read_active_branches', ['company', 'branch', 'branch']);
    expect(handle.prepare).not.toHaveBeenCalled();
    expect(retiredAdapter('org-sources.ts')).not.toContain('ORG_ACTIVE_BRANCHES_SOURCE');
  });

  it('routes the roster department tree through one native owner kind', async () => {
    const {rosterOrganizationFacts} = await import('@erpx/organization-server/adapters/people-roster-facts');
    all.mockClear();
    const handle = db();
    const rows = [{id: 'department', display_name: 'Department', branch_id: null, branch_name: null}] as never[];
    all.mockResolvedValueOnce(rows);
    await expect(rosterOrganizationFacts(handle).readDepartments('anchor', 'company', 'company', 'company', null, null, null, true, 'department'))
      .resolves.toBe(rows);
    expect(all).toHaveBeenCalledWith(handle, 'company', 'roster_read_departments', ['anchor', 'company', 'company', 'company', null, null, null, true, 'department']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('routes the roster coverage gaps through one native owner kind', async () => {
    const {rosterOrganizationFacts} = await import('@erpx/organization-server/adapters/people-roster-facts');
    all.mockClear();
    const handle = db();
    const rows = [{person_id: 'person', legal_name: 'Person', engagement_id: 'engagement', week_start: '2026-01-05'}] as never[];
    all.mockResolvedValueOnce(rows);
    await expect(rosterOrganizationFacts(handle).readRosterGaps('2026-01-05', 'company', 'department', '2026-01-05', '2026-01-05', '2026-01-05', '2026-01-05', '2026-01-05'))
      .resolves.toBe(rows);
    expect(all).toHaveBeenCalledWith(handle, 'company', 'roster_read_gaps', ['2026-01-05', 'company', 'department', '2026-01-05', '2026-01-05', '2026-01-05', '2026-01-05', '2026-01-05']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('routes the project-worker organization image through one native owner kind', async () => {
    const {projectWorkerOrganizationSource} = await import('@erpx/organization-server/adapters/project-worker-startup-sources');
    all.mockClear();
    one.mockClear();
    const handle = db();
    all.mockResolvedValueOnce([] as never[]);
    all.mockResolvedValueOnce([] as never[]);
    all.mockResolvedValueOnce([] as never[]);
    one.mockResolvedValueOnce({image: 'image'} as never);
    await expect(projectWorkerOrganizationSource(handle, 'company')).resolves.toEqual({nodes: [], positions: [], levels: [], image: 'image'});
    expect(one).toHaveBeenCalledWith(handle, 'company', 'project_worker_source_image', ['company', 'company', 'company', 'company']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('routes active front companies by the caller-supplied Company ids', async () => {
    const {frontActiveCompanies} = await import('@erpx/organization-server/adapters/front-company-options');
    all.mockClear();
    const handle = db();
    const rows = [{id: 'company-a', slug: 'a'}] as never[];
    all.mockResolvedValueOnce(rows);
    await expect(frontActiveCompanies(handle, ['company-a', 'company-b'])).resolves.toBe(rows);
    expect(all).toHaveBeenCalledWith(handle, 'company-a', 'front_active_companies', ['company-a', 'company-b']);
    all.mockClear();
    await expect(frontActiveCompanies(handle, [])).resolves.toEqual([]);
    expect(all).not.toHaveBeenCalled();
  });

  it('routes both roster-required reads through one native owner kind', async () => {
    const {peopleDirectoryOrganizationFacts} = await import('@erpx/organization-server/adapters/people-directory-facts');
    one.mockClear();
    const handle = db();
    const facts = peopleDirectoryOrganizationFacts(handle);
    one.mockResolvedValueOnce({roster_required: 1} as never);
    await expect(facts.readSaveDirectoryPersonPrevious('company', 'position')).resolves.toEqual({roster_required: 1});
    one.mockResolvedValueOnce({roster_required: 1} as never);
    await expect(facts.readSaveDirectoryPersonNext('company', 'position')).resolves.toEqual({roster_required: 1});
    expect(one.mock.calls).toEqual([
      [handle, 'company', 'people_directory_roster_required', ['company', 'position']],
      [handle, 'company', 'people_directory_roster_required', ['company', 'position']],
    ]);
  });

  it('retired: the IAM snapshot TS producer is absent; the spaced organization_nodes projection is retained', async () => {
    expect(retiredAdapter('identity-snapshot-sources.ts')).toBe('');
    expect(retiredPublic('identity-snapshot-sources.ts')).toBe('');
    expect(retiredAdapter('identity-snapshot-sources.ts')).not.toContain('identitySnapshotSources');
    const spaced = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('FROM','organization_nodes')).toBe('FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes');
  });

  it('shares one canonical alias=organization_nodes projection across the collaboration notification snapshot source map', async () => {
    const {collaborationNotificationSnapshotSources} = await import('../../../modules/organization/server/src/adapters/collaboration-notification-snapshot-sources');
    const p = collaborationNotificationSnapshotSources();
    const keys = [
      'organization_channels_organization_nodes_from',
      'organization_node_channels_organization_nodes_from',
      'people_roster_facts_organization_nodes_from',
    ] as const;
    const expected = 'FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes';
    for (const key of keys) expect(p[key]).toBe(expected);
  });

  it('shares one canonical alias=organization_nodes projection across the collaboration snapshot source map', async () => {
    const spaced = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    const {collaborationNotificationSnapshotSources} = await import('../../../modules/organization/server/src/adapters/collaboration-notification-snapshot-sources');
    const cn = collaborationNotificationSnapshotSources();
    const projection = spaced.ORG_NODES_SPACED_CLAUSE('FROM','organization_nodes');
    for (const key of [
      'organization_channels_organization_nodes_from',
      'organization_node_channels_organization_nodes_from',
      'people_roster_facts_organization_nodes_from',
    ] as const) expect(cn[key]).toBe(projection);
    expect(projection).toBe('FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes');
    expect(retiredAdapter('identity-snapshot-sources.ts')).toBe('');
  });

  it('shares one canonical alias=l staff_levels projection across the people/payroll final-owner source map', async () => {
    const {peoplePayrollFinalOwnerProjections} = await import('../../../modules/organization/server/src/adapters/people-payroll-final-owner-projections');
    const p = peoplePayrollFinalOwnerProjections();
    const keys = [
      'executive_engagement_source_staff_levels_l_join',
      'executive_report_sources_staff_levels_l_join',
      'organization_roster_facts_staff_levels_l_join',
      'workflow_approvals_facts_staff_levels_l_join',
    ] as const;
    const expected = 'JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l';
    for (const key of keys) expect(p[key]).toBe(expected);
  });

  it('shares canonical alias=n/c organization_nodes and alias=op organization_positions joins across the people/payroll final-owner source map', async () => {
    const {peoplePayrollFinalOwnerProjections} = await import('../../../modules/organization/server/src/adapters/people-payroll-final-owner-projections');
    const p = peoplePayrollFinalOwnerProjections();
    const nodesN = [
      'executive_report_sources_organization_nodes_n_join',
      'people_evaluation_organization_nodes_n_join',
      'workflow_flow_routing_facts_organization_nodes_n_join',
    ] as const;
    const nodesC = [
      'executive_report_sources_organization_nodes_c_join',
      'profile_work_organization_nodes_c_join',
      'people_directory_repository_organization_nodes_c_join',
    ] as const;
    const positionsOp = [
      'profile_work_organization_positions_op_join',
      'people_directory_repository_organization_positions_op_join',
    ] as const;
    const nodesExpected = 'JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes)';
    const firstN = p[nodesN[0]];
    const firstC = p[nodesC[0]];
    const firstOp = p[positionsOp[0]];
    for (const key of nodesN) expect(p[key]).toBe(firstN);
    for (const key of nodesC) expect(p[key]).toBe(firstC);
    for (const key of positionsOp) expect(p[key]).toBe(firstOp);
    expect(firstN).toBe(`${nodesExpected} n`);
    expect(firstC).toBe(`${nodesExpected} c`);
    expect(firstOp).toBe('JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) op');
  });

  it('retired: the IAM snapshot spaced-projection map is absent; collaboration spaced projections retained', async () => {
    const c = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    const {collaborationNotificationSnapshotSources} = await import('../../../modules/organization/server/src/adapters/collaboration-notification-snapshot-sources');
    const cn = collaborationNotificationSnapshotSources();
    expect(retiredAdapter('identity-snapshot-sources.ts')).toBe('');
    expect(retiredPublic('identity-snapshot-sources.ts')).toBe('');
    expect(retiredAdapter('identity-snapshot-sources.ts')).not.toContain('identitySnapshotSources');
    expect(readdirSync(resolve(__dirname, '../../../modules/organization/server/src/adapters'))).not.toContain('learning-talent-snapshot-sources.ts');
    expect(readdirSync(resolve(__dirname, '../../../modules/organization/server/src/public'))).not.toContain('learning-talent-snapshot-sources.ts');
    expect(cn.organization_channels_organization_nodes_n_from).toBe(c.ORG_NODES_SPACED_CLAUSE('FROM','n'));
    expect(c.ORG_NODES_SPACED_CLAUSE('FROM','n')).toBe('FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n');
    expect(c.ORG_NODES_SPACED_CLAUSE('JOIN','c')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c');
    expect(c.ORG_NODES_SPACED_CLAUSE('FROM','b')).toBe('FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b');
    expect(c.ORG_NODES_SPACED_CLAUSE('JOIN','n')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n');
    expect(c.ORG_NODES_SPACED_CLAUSE('JOIN','b')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b');
  });

  it('retired: the IAM snapshot and shared read-tail TS producers are absent; spaced C_FROM literal retained', async () => {
    const spaced = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    expect(retiredAdapter('identity-snapshot-sources.ts')).toBe('');
    expect(retiredPublic('identity-snapshot-sources.ts')).toBe('');
    expect(retiredAdapter('organization-read-tail-sources.ts')).toBe('');
    expect(retiredAdapter('organization-read-tail-sources.ts')).not.toContain('STAFF_LEVELS_L_JOIN');
    expect(retiredAdapter('organization-read-tail-sources.ts')).not.toContain('NODE_BRANCH_ACTIVE');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('FROM','c')).toBe('FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c');
  });

  it('delegates the evaluation active-id read to the native lane-24 client and placement to the owner', async () => {
    const {peopleEvaluationOrganizationFacts} = await import('@erpx/organization-server/adapters/people-evaluation-facts');
    const {peoplePlacementBatchFacts} = await import('@erpx/organization-server/adapters/people-placement-batch-facts');
    const actor = {holdingId: 'h001', holdingSlug: 'acme', companyId: 'company'};
    laneMarketLevels.mockClear();
    const seen: string[] = [];
    const handle = {prepare: vi.fn((sql: string) => {seen.push(sql); return {bind: vi.fn()};})} as unknown as SqlDatabase;
    await expect(peopleEvaluationOrganizationFacts(handle, actor).readImportEvaluationMarketLevels('company')).resolves.toEqual({
      results: [], success: true, meta: {changes: 0, duration: 0},
    });
    expect(laneMarketLevels).toHaveBeenCalledWith(actor, 'company');
    expect(seen).toEqual([]);
    all.mockClear();
    await expect(peoplePlacementBatchFacts(handle).activePositions('company')).resolves.toEqual({results: []});
    expect(all).toHaveBeenCalledWith(handle, 'company', 'people_placement_active_positions', ['company']);
    expect(seen).toEqual([]);
    expect(retiredAdapter('org-sources.ts')).not.toContain('activeIdByCompanySource');
  });

  it('retired: department absence guard TS helper is absent; native Rust owner keeps the guard', () => {
    expect(retiredAdapter('organization-read-tail-sources.ts')).toBe('');
    expect(retiredAdapter('organization-read-tail-sources.ts')).not.toContain('departmentSnapshotMissing');
  });

  it('retired: attachment version guard TS helper is absent; native Rust owner keeps the guard', () => {
    expect(retiredAdapter('organization-read-tail-sources.ts')).toBe('');
    expect(retiredAdapter('organization-read-tail-sources.ts')).not.toContain('ownerVersionGuardSource');
  });

  it('retired: the people-payroll verified-context TS projections are absent', () => {
    expect(retiredAdapter('people-payroll-verified-context-projections.ts')).toBe('');
    expect(retiredPublic('people-payroll-verified-context-projections.ts')).toBe('');
    expect(retiredAdapter('people-payroll-verified-context-projections.ts')).not.toContain('peopleVerifiedContextProjections');
  });

  it('renders byte-identical alias/keyword-parameterized final-owner projections', async () => {
    const {peoplePayrollFinalOwnerProjections} = await import('../../../modules/organization/server/src/adapters/people-payroll-final-owner-projections');
    const p = peoplePayrollFinalOwnerProjections();
    const nodeCols = '"id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision"';
    const posCols = '"id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required"';
    const staffCols = '"id","company_id","code","name","rank","active","version","created_at","updated_at","level_number"';
    const strip = (s: string) => s.replace(/^(FROM|JOIN) /, '');
    const bJoin = p.executive_report_sources_organization_nodes_b_join;
    const nFrom = p.operations_staff_settings_facts_organization_nodes_n_from;
    expect(bJoin).toBe(`JOIN (SELECT ${nodeCols} FROM organization_nodes) b`);
    expect(nFrom).toBe(`FROM (SELECT ${nodeCols} FROM organization_nodes) n`);
    expect(strip(bJoin).replace(' b', ' A')).toBe(strip(nFrom).replace(' n', ' A'));
    const posFrom = p.operations_staff_settings_facts_organization_positions_from;
    const pFrom = p.organization_authority_people_organization_positions_p_from;
    expect(posFrom).toBe(`FROM (SELECT ${posCols} FROM organization_positions) organization_positions`);
    expect(pFrom).toBe(`FROM (SELECT ${posCols} FROM organization_positions) p`);
    expect(strip(posFrom).replace(') organization_positions', ') A')).toBe(strip(pFrom).replace(') p', ') A'));
    const staffFrom = p.executive_metric_projections_staff_levels_from;
    expect(staffFrom).toBe(`FROM (SELECT ${staffCols} FROM staff_levels) staff_levels`);
    expect(strip(staffFrom).replace(') staff_levels', ') l')).toBe(
      strip(p.executive_engagement_source_staff_levels_l_join));
  });

});

describe('Organization read-tail r30 native cutover — finance starter node list', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'finance_starter_organization_nodes';
  const SQL = "SELECT id,kind,display_name FROM organization_nodes WHERE company_id=? AND kind IN ('branch','department') AND status='active' ORDER BY kind,id";
  const CALL = `nativeOrgAll<{id:string;kind:string;display_name:string}>(db,companyId,'${KIND}',[companyId])`;

  it('deletes the TS literal and sends only the typed kind and Company bind', async () => {
    const source = read('finance-starter-sources.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(CALL);
    expect(source).toContain("import {nativeOrgAll, nativeOrgLock} from './native-organization-owner-write';");
    expect(source.split('nativeOrgAll<').length - 1).toBe(1);
    expect(source.split(KIND).length - 1).toBe(1);
    // The Company-owning row lock is planned by the native lock registry.
    expect(source).toContain("'org_lock_finance_starter_company'");
    expect(source).not.toContain('FOR UPDATE');
    const {financeStarterOrganizationNodes, lockFinanceStarterCompany} = await import(
      '../../../modules/organization/server/src/adapters/finance-starter-sources'
    );
    expect(lockFinanceStarterCompany).toBeTypeOf('function');
    lock.mockClear();
    const db = {prepare: vi.fn(() => {throw new Error('TS read tail must not build SQL');})} as unknown as SqlDatabase;
    await expect(lockFinanceStarterCompany(db, 'company-1')).resolves.toBeNull();
    expect(lock).toHaveBeenCalledWith(db, 'company-1', 'org_lock_finance_starter_company', ['company-1']);
    all.mockClear();
    const rows = [
      {id: 'n1', kind: 'branch', display_name: 'New York'},
      {id: 'n2', kind: 'department', display_name: 'Finance'},
    ];
    all.mockResolvedValueOnce(rows);
    await expect(financeStarterOrganizationNodes(db, 'company-1')).resolves.toBe(rows);
    expect(all).toHaveBeenCalledWith(db, 'company-1', KIND, ['company-1']);
    expect(db.prepare).not.toHaveBeenCalled();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('884e6239956ea25739936acc37fdee49c341f7dfa062478905c548507826a501');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const FINANCE_STARTER_ORGANIZATION_NODES: &str = "${KIND}";`);
    expect(registry).toContain(`    FINANCE_STARTER_ORGANIZATION_NODES,\n`);
    expect(registry).toContain(`        FINANCE_STARTER_ORGANIZATION_NODES => {\n            "${SQL}"\n        }`);
    expect(registry).not.toMatch(/FINANCE_STARTER_ORGANIZATION_NODES => \{[\s\S]{0,200}(INSERT|UPDATE|DELETE|FOR UPDATE|LOCK TABLE)/);
  });

  it('retirement:ts-statements records the cumulative native cutover', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, {withFileTypes: true})) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(33);
    expect(total).toBeLessThan(189);
    // The shared read literal was fully deleted from people-lifecycle-facts.ts
    // after both former consumers moved to the native owner, so the file KPI
    // reaches zero.
    expect(read('people-lifecycle-facts.ts').split('SELECT ').length - 1).toBe(0);
  });
});

describe('Organization people-lifecycle node read native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'people_lifecycle_data_nodes';
  const SQL = "SELECT id,display_name name,kind FROM organization_nodes WHERE company_id=? AND status='active' ORDER BY display_name,id";
  const CALL = `nativeOrgAll<{`;

  it('deletes the TS literal and sends only the typed kind and Company bind', async () => {
    const source = read('people-lifecycle-facts.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(CALL);
    expect(source).toContain(`}>(database, companyId, '${KIND}', [companyId]).then(results => ({ results }));`);
    expect(source).toContain("import { nativeOrgAll, nativeOrgLock, nativeOrgOne, nativeOrgStatement } from './native-organization-owner-write';");
    expect(source.split(KIND).length - 1).toBe(1);
    // The retained Company-owning row lock and package effects stay untouched.
    expect(source).toContain("'org_lock_lifecycle_position_row'");
    const {peopleLifecycleOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/people-lifecycle-facts'
    );
    all.mockClear();
    const handle = db();
    const rows = [{id: 'n1', name: 'Finance', kind: 'department'}];
    all.mockResolvedValueOnce(rows);
    await expect(peopleLifecycleOrganizationFacts(handle).readPeopleLifecycleDataNodes('company-1')).resolves.toEqual({results: rows});
    expect(all).toHaveBeenCalledWith(handle, 'company-1', KIND, ['company-1']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('540b876572f469cd4d0092a855ae17077479bf52f073e39a0f7fb49ef10ca2b8');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const PEOPLE_LIFECYCLE_DATA_NODES: &str = "${KIND}";`);
    expect(registry).toContain(`    PEOPLE_LIFECYCLE_DATA_NODES,\n`);
    expect(registry).toContain(`        PEOPLE_LIFECYCLE_DATA_NODES => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/PEOPLE_LIFECYCLE_DATA_NODES => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization lifecycle save position native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'lifecycle_read_save_position';
  const SQL = "SELECT level_id,branch_id,department_id FROM organization_positions WHERE company_id=? AND id=?";

  it('deletes the TS literal and sends the typed kind with both positional values', async () => {
    const source = read('people-lifecycle-facts.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(`}>(database, companyId, '${KIND}', [companyId, positionId]);`);
    expect(source.split(KIND).length - 1).toBe(1);
    // The Company-owning row lock on the lifecycle position stays excluded.
    expect(source).toContain("'org_lock_lifecycle_position_row'");
    const {peopleLifecycleOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/people-lifecycle-facts'
    );
    one.mockClear();
    const handle = db();
    const row = {level_id: 'level', branch_id: null, department_id: 'department'};
    one.mockResolvedValueOnce(row);
    await expect(peopleLifecycleOrganizationFacts(handle).readSaveLifecyclePosition('company-1', 'position-1')).resolves.toBe(row);
    expect(one).toHaveBeenCalledWith(handle, 'company-1', KIND, ['company-1', 'position-1']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('keeps the nullable single-row parity for a missing position', async () => {
    const {peopleLifecycleOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/people-lifecycle-facts'
    );
    one.mockClear();
    one.mockResolvedValueOnce(null);
    await expect(peopleLifecycleOrganizationFacts(db()).readSaveLifecyclePosition('company-1', 'position-1')).resolves.toBeNull();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('3890b4ecb403e95cc95d4e0a80fb9ca8403a313d6b4b487e0a3247d4fa6c4911');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const LIFECYCLE_READ_SAVE_POSITION: &str = "${KIND}";`);
    expect(registry).toContain(`    LIFECYCLE_READ_SAVE_POSITION,\n`);
    expect(registry).toContain(`        LIFECYCLE_READ_SAVE_POSITION => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/LIFECYCLE_READ_SAVE_POSITION => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization lifecycle rehire position native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'lifecycle_read_rehire_position';
  const SQL = 'SELECT * FROM organization_positions WHERE company_id=? AND id=? AND active=1';

  it('deletes the TS literal/helper render and sends the typed kind with both values', async () => {
    const source = read('people-lifecycle-facts.ts');
    expect(source).not.toContain(SQL);
    expect(source).not.toContain('activePositionById');
    expect(source).toContain(`}>(database, companyId, '${KIND}', [companyId, positionId]);`);
    expect(source.split(KIND).length - 1).toBe(1);
    // The Company-owning FOR UPDATE lock on the lifecycle position stays excluded.
    expect(source).toContain("'org_lock_lifecycle_position_row'");
    const {peopleLifecycleOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/people-lifecycle-facts'
    );
    one.mockClear();
    const handle = db();
    const row = {branch_id: null, department_id: 'department', level_id: 'level', title: 'Engineer'};
    one.mockResolvedValueOnce(row);
    await expect(peopleLifecycleOrganizationFacts(handle).readCreateRehireEngagementPosition('company-1', 'position-1')).resolves.toBe(row);
    expect(one).toHaveBeenCalledWith(handle, 'company-1', KIND, ['company-1', 'position-1']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('keeps the nullable single-row parity for an inactive or missing position', async () => {
    const {peopleLifecycleOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/people-lifecycle-facts'
    );
    one.mockClear();
    one.mockResolvedValueOnce(null);
    await expect(peopleLifecycleOrganizationFacts(db()).readCreateRehireEngagementPosition('company-1', 'position-1')).resolves.toBeNull();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('5e19e3c48061ce902c502bdeb5668f2731ef1ce622754de690c0203bbbba87c3');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const LIFECYCLE_READ_REHIRE_POSITION: &str = "${KIND}";`);
    expect(registry).toContain(`    LIFECYCLE_READ_REHIRE_POSITION,\n`);
    expect(registry).toContain(`        LIFECYCLE_READ_REHIRE_POSITION => {\n            "${SQL}"\n        }`);
    const rehire = registry.match(/LIFECYCLE_READ_REHIRE_POSITION => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(rehire).toBe(SQL);
    expect(rehire.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(rehire).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization lifecycle worker position native cutover', () => {
  const KIND = 'lifecycle_read_rehire_position';

  it('reuses the owner kind and preserves the pg QueryResult shape', async () => {
    const source = readFileSync(resolve(__dirname, '../../../modules/organization/server/src/adapters/people-lifecycle-worker-effects.ts'), 'utf8');
    expect(source).not.toContain('activePositionById');
    expect(source).not.toContain('organization-column-alias-families-r38');
    expect(source).toContain(`nativeOrgAll<LifecyclePositionFacts>(database, company_id, '${KIND}', [company_id, positionId]).then(rows => ({ rows, rowCount: rows.length }))`);
    const {lifecycleOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/people-lifecycle-worker-effects'
    );
    all.mockClear();
    const row = {branch_id: null, department_id: 'department', level_id: 'level', title: 'Engineer'};
    all.mockResolvedValueOnce([row]);
    await expect(lifecycleOrganizationFacts({} as never).readPosition('company-1', 'position-1')).resolves.toEqual({rows: [row], rowCount: 1});
    expect(all).toHaveBeenCalledWith(expect.anything(), 'company-1', KIND, ['company-1', 'position-1']);
    all.mockResolvedValueOnce([]);
    await expect(lifecycleOrganizationFacts({} as never).readPosition('company-1', null)).resolves.toEqual({rows: [], rowCount: 0});
  });
});

describe('Organization draft leave-defaults read native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'draft_read_leave_defaults';
  const SQL = 'SELECT level_id,version,policy_version_id FROM level_leave_defaults WHERE company_id=? ORDER BY level_id,version';

  it('deletes the TS literal and sends only the typed kind and Company value', () => {
    const source = read('organization-drafts.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(`leave:await nativeOrgAll<{level_id:string;version:number;policy_version_id:string}>(db,companyId,'${KIND}',[companyId]),`);
    expect(source.split(KIND).length - 1).toBe(1);
    // The claim and advisory-lock reads now use native lock kinds.
    expect(source).toContain("'org_lock_draft_request'");
    expect(source).toContain("'org_lock_draft_drain_advisory'");
    expect(source).not.toContain('FOR UPDATE');
    expect(source).not.toContain('pg_try_advisory_xact_lock');
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('39766df8411791c865f7e18e2345f03211fd68b13bce02adc1d6b5b54409b7f7');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const DRAFT_READ_LEAVE_DEFAULTS: &str = "${KIND}";`);
    expect(registry).toContain(`    DRAFT_READ_LEAVE_DEFAULTS,\n`);
    expect(registry).toContain(`        DRAFT_READ_LEAVE_DEFAULTS => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/DRAFT_READ_LEAVE_DEFAULTS => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization change-event snapshot read native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const APPLIED = "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=? AND action='applied' ORDER BY created_at DESC LIMIT 1";
  const SUBMITTED = "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=? AND action='submitted' ORDER BY created_at DESC,id DESC LIMIT 1";

  it('deletes both TS renders and sends only typed kinds with the Company value', () => {
    const drafts = read('organization-drafts.ts');
    const org = read('organization.ts');
    expect(drafts).not.toContain(APPLIED);
    expect(org).not.toContain(SUBMITTED);
    expect(drafts).not.toContain('snapshotJsonByAction');
    expect(org).not.toContain('snapshotJsonByAction');
    expect(drafts).toContain("nativeOrgAll<{snapshot_json:string}>(db,companyId,'change_event_snapshot_applied',[id])");
    expect(org).toContain("nativeOrgAll<{snapshot_json:string}>(db,companyId,'change_event_snapshot_submitted',[id])");
    expect(drafts.split('change_event_snapshot_applied').length - 1).toBe(1);
    expect(org.split('change_event_snapshot_submitted').length - 1).toBe(1);
  });

  it('pins both byte-identical read-only statements in the Rust registry', () => {
    expect(sha(APPLIED)).toBe('c2440b239c1bd6e293774e4b15ebc6c9515966a4b787401fd5a3bc995f4cd880');
    expect(sha(SUBMITTED)).toBe('cf2d32fbb2e088beaddb7b0ada30f1f82ecfd2a3da5a261594ebcafbf15f3e7c');
    const registry = read('organization_owner_write.rs');
    for (const [kind, sql] of [
      ['CHANGE_EVENT_SNAPSHOT_APPLIED', APPLIED],
      ['CHANGE_EVENT_SNAPSHOT_SUBMITTED', SUBMITTED],
    ]) {
      expect(registry).toContain(`${kind}: &str = `);
      expect(registry).toContain(`        ${kind} => {\n            "${sql}"\n        }`);
    }
  });
});

describe('Organization attachment source image native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'attachment_organization_source_image';
  const SQL = "SELECT to_jsonb(company)::text image FROM organization_nodes company WHERE company.id=? AND company.kind='company'";

  it('deletes the TS literal and maps the typed single-row read to the image value', async () => {
    const source = read('attachment-read-sources.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(`nativeOrgOne<{image:string}>(database,companyId,'${KIND}',[companyId]).then(row=>row?.image??null)`);
    expect(source.split(KIND).length - 1).toBe(1);
    // The table lock is a separate statement and stays byte-identical.
    expect(source).toContain("'org_lock_foundation_attachment_source'");
    const {foundationAttachmentOrganizationSourceImage} = await import(
      '../../../modules/organization/server/src/adapters/attachment-read-sources'
    );
    one.mockClear();
    const handle = db();
    one.mockResolvedValueOnce({image: '{"id":"company"}'});
    await expect(foundationAttachmentOrganizationSourceImage(handle, 'company-1')).resolves.toBe('{"id":"company"}');
    expect(one).toHaveBeenCalledWith(handle, 'company-1', KIND, ['company-1']);
    expect(handle.prepare).not.toHaveBeenCalled();
    one.mockResolvedValueOnce(null);
    await expect(foundationAttachmentOrganizationSourceImage(handle, 'company-1')).resolves.toBeNull();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('17d882597c91fc202c157067d2c6d6ef72fdc077bf010ba1fd4a356aee72aff1');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const ATTACHMENT_ORGANIZATION_SOURCE_IMAGE: &str = "${KIND}";`);
    expect(registry).toContain(`    ATTACHMENT_ORGANIZATION_SOURCE_IMAGE,\n`);
    expect(registry).toContain(`        ATTACHMENT_ORGANIZATION_SOURCE_IMAGE => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/ATTACHMENT_ORGANIZATION_SOURCE_IMAGE => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization attachment node/change source image native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const NODE_KIND = 'attachment_source_node_image';
  const CHANGE_KIND = 'attachment_source_change_image';
  const NODE = "SELECT jsonb_build_object('node',to_jsonb(node),'company',(SELECT to_jsonb(company) FROM organization_nodes company WHERE company.id=node.company_id AND company.kind='company'),\n 'branch',(SELECT to_jsonb(branch) FROM organization_nodes branch WHERE branch.id=node.branch_id AND branch.company_id=node.company_id))::text image FROM organization_nodes node WHERE node.id=? AND node.company_id=? AND node.kind IN('company','headquarters','branch','department')";
  const CHANGE = "SELECT jsonb_build_object('change',to_jsonb(change),'target',(SELECT to_jsonb(node) FROM organization_nodes node WHERE node.id=change.target_node_id AND node.company_id=change.company_id),\n 'branch',(SELECT to_jsonb(branch) FROM organization_nodes branch WHERE branch.id=change.branch_id AND branch.company_id=change.company_id),\n 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id) FROM organization_node_change_events event WHERE event.change_id=change.id AND event.company_id=change.company_id))::text image FROM organization_node_changes change WHERE change.id=? AND change.company_id=?";

  it('deletes both jsonb literals and sends typed kinds with id + Company', async () => {
    const source = read('attachment-read-sources.ts');
    expect(source).not.toContain("jsonb_build_object('node'");
    expect(source).not.toContain("jsonb_build_object('change'");
    expect(source).not.toContain('correlatedNodeJson');
    expect(source).toContain(`const kind=type==='organization_node'?'${NODE_KIND}':'${CHANGE_KIND}';`);
    const {organizationAttachmentReadSourceImage} = await import(
      '../../../modules/organization/server/src/adapters/attachment-read-sources'
    );
    one.mockClear();
    const handle = db();
    one.mockResolvedValueOnce({image: '{"node":1}'});
    await expect(organizationAttachmentReadSourceImage(handle, {companyId: 'company-1'} as never, 'organization_node', 'node-1')).resolves.toBe('{"node":1}');
    expect(one).toHaveBeenLastCalledWith(handle, 'company-1', NODE_KIND, ['node-1', 'company-1']);
    one.mockResolvedValueOnce({image: '{"change":1}'});
    await expect(organizationAttachmentReadSourceImage(handle, {companyId: 'company-1'} as never, 'organization_change', 'change-1')).resolves.toBe('{"change":1}');
    expect(one).toHaveBeenLastCalledWith(handle, 'company-1', CHANGE_KIND, ['change-1', 'company-1']);
    one.mockResolvedValueOnce(null);
    await expect(organizationAttachmentReadSourceImage(handle, {companyId: 'company-1'} as never, 'organization_node', 'missing')).resolves.toBeNull();
    one.mockClear();
    await expect(organizationAttachmentReadSourceImage(handle, {companyId: 'company-1'} as never, 'other', 'id')).resolves.toBeNull();
    expect(one).not.toHaveBeenCalled();
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('pins both byte-identical statements in the Rust registry', () => {
    expect(sha(NODE)).toBe('4afd53d02e091f8a396967449f970ef417ca6fbef48631927a80ef4862c4869c');
    expect(sha(CHANGE)).toBe('8bf5a70d64fb60dec0e17c73402665ba99e52b0b9da09ee9d16f4e14070b3769');
    const registry = read('organization_owner_write.rs');
    for (const [kind, sql] of [
      ['ATTACHMENT_SOURCE_NODE_IMAGE', NODE],
      ['ATTACHMENT_SOURCE_CHANGE_IMAGE', CHANGE],
    ]) {
      const escaped = sql.replace(/\n/g, '\\n');
      expect(registry).toContain(`${kind}: &str = `);
      expect(registry).toContain(`        ${kind} => {\n            "${escaped}"\n        }`);
    }
  });
});

describe('Organization staff settings levels read native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'staff_settings_list_levels';
  const SQL = 'SELECT * FROM staff_levels WHERE company_id=? ORDER BY level_number ASC NULLS LAST,rank DESC,code';

  it('deletes the TS literal and keeps the retained {results} shape', async () => {
    const source = read('operations-staff-settings-facts.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(`}>(database, companyId, '${KIND}', [companyId]).then(results => ({ results }));`);
    expect(source.split(KIND).length - 1).toBe(1);
    // The four caller-unit guards are native assertions; the department lookup is native.
    for (const kind of ['staff_settings_guard_level_version','staff_settings_guard_level_active','staff_settings_guard_department','staff_settings_guard_head_version'])
      expect(source).toContain(`'${kind}'`);
    expect(source).not.toContain('ownerVersionGuardSource');
    expect(source).toContain("'staff_settings_read_department_branch',[id,companyId]");
    const {StaffSettingsOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/operations-staff-settings-facts'
    );
    all.mockClear();
    const handle = db();
    const rows = [{id: 'level', company_id: 'company-1', code: 'L1'}];
    all.mockResolvedValueOnce(rows);
    await expect(StaffSettingsOrganizationFacts(handle).readListLevelsEffect('company-1')).resolves.toEqual({results: rows});
    expect(all).toHaveBeenCalledWith(handle, 'company-1', KIND, ['company-1']);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('b1fdab87dcf08acf4996e6279eae4cf67715507f6d61d3d448fbdc4a1453bfdf');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const STAFF_SETTINGS_LIST_LEVELS: &str = "${KIND}";`);
    expect(registry).toContain(`    STAFF_SETTINGS_LIST_LEVELS,\n`);
    expect(registry).toContain(`        STAFF_SETTINGS_LIST_LEVELS => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/STAFF_SETTINGS_LIST_LEVELS => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization staff policy request route head native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'staff_policy_request_route_head';
  const SQL = "SELECT h.person_id,h.version FROM department_heads h JOIN organization_nodes n ON n.id=h.department_id WHERE h.company_id=? AND h.department_id=? AND n.company_id=h.company_id AND n.status='active' AND n.kind='department'";

  it('deletes the TS literal and returns the typed head row or null', async () => {
    const source = read('operations-staff-policy-facts.ts');
    expect(source).not.toContain(SQL);
    expect(source).toContain(`}>(database, companyId, '${KIND}', [companyId, department_id]);`);
    expect(source.split(KIND).length - 1).toBe(1);
    const {StaffPolicyOrganizationFacts} = await import(
      '../../../modules/organization/server/src/adapters/operations-staff-policy-facts'
    );
    one.mockClear();
    const handle = db();
    const row = {person_id: 'person', version: 2};
    one.mockResolvedValueOnce(row);
    await expect(StaffPolicyOrganizationFacts(handle).readRequestRouteHead('company-1', 'department-1')).resolves.toBe(row);
    expect(one).toHaveBeenCalledWith(handle, 'company-1', KIND, ['company-1', 'department-1']);
    one.mockResolvedValueOnce(null);
    await expect(StaffPolicyOrganizationFacts(handle).readRequestRouteHead('company-1', 'department-1')).resolves.toBeNull();
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('03c113f88d99c3cfaa8ee4f03f8616f8a0a32df2f3efe037b31e5d57f104d250');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const STAFF_POLICY_REQUEST_ROUTE_HEAD: &str = "${KIND}";`);
    expect(registry).toContain(`    STAFF_POLICY_REQUEST_ROUTE_HEAD,\n`);
    expect(registry).toContain(`        STAFF_POLICY_REQUEST_ROUTE_HEAD => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/STAFF_POLICY_REQUEST_ROUTE_HEAD => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization draft request list native cutover', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const source = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const KIND = 'draft_read_requests';
  const SQL = 'SELECT id,item_keys,state,last_error,change_id FROM organization_draft_requests WHERE draft_id=? ORDER BY created_at,id';

  it('deletes the TS literal and threads the Company through the requests port', () => {
    const drafts = read('organization-drafts.ts');
    expect(drafts).not.toContain(SQL);
    expect(drafts).toContain(`requests:async(companyId,id)=>nativeOrgAll<DraftRequest>(db,companyId,'${KIND}',[id]),`);
    expect(drafts.split(KIND).length - 1).toBe(1);
    const app = source('application/organization-drafts.ts');
    expect(app).toContain('requests(companyId:string,id:string):Promise<DraftRequest[]>');
    expect(app).toContain('ports.requests(actor.companyId,draft.id)');
    // The claim and advisory-lock reads now use native lock kinds.
    expect(drafts).toContain("'org_lock_draft_request'");
    expect(drafts).toContain("'org_lock_draft_drain_advisory'");
    expect(app).toContain("claim(companyId:string,id:string):Promise<ClaimedDraftRequest|null>");
    expect(app).toContain('p.claim(selected.company_id,selected.id)');
    expect(drafts).not.toContain('FOR UPDATE');
    expect(drafts).not.toContain('pg_try_advisory_xact_lock');
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(SQL)).toBe('acd62f94cd510e0d5fc8d05fa9bb9b0b1e53e88c28810a9669f85d479fcb7438');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const DRAFT_READ_REQUESTS: &str = "${KIND}";`);
    expect(registry).toContain(`    DRAFT_READ_REQUESTS,\n`);
    expect(registry).toContain(`        DRAFT_READ_REQUESTS => {\n            "${SQL}"\n        }`);
    const arm = registry.match(/DRAFT_READ_REQUESTS => \{\n            "([^"]+)"\n        \}/)?.[1] ?? '';
    expect(arm).toBe(SQL);
    expect(arm.toUpperCase().startsWith('SELECT ')).toBe(true);
    expect(arm).not.toMatch(/INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });
});

describe('Organization POS facts native cutover — PMS hospitality branches and POS daily branch', () => {
  const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
  const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
  const sha = (value: string) => createHash('sha256').update(value).digest('hex');
  const HOSP_KIND = 'org_read_pms_hospitality_branches';
  const HOSP_SQL = "SELECT id,display_name name FROM organization_nodes WHERE company_id=? AND kind='branch' AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name";
  const POS_KIND = 'org_read_branch_by_id_company';
  const POS_SQL = "SELECT id FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch'";

  it('routes PMS hospitality branches through one native owner kind', async () => {
    const {pmsHospitalitySetupOrganizationFacts} = await import('@erpx/organization-server/adapters/pms-hospitality-setup-facts');
    const source = read('pms-hospitality-setup-facts.ts');
    expect(source).not.toContain(HOSP_SQL);
    expect(source).not.toContain('branchOptionalId');
    expect(source).toContain(`'${HOSP_KIND}'`);
    all.mockClear();
    const handle = db();
    const rows = [{id: 'branch-a', name: 'Alpha'}, {id: 'branch-b', name: 'Beta'}] as never[];
    all.mockResolvedValueOnce(rows);
    await expect(pmsHospitalitySetupOrganizationFacts(handle).branches({company: 'company', branchId: null, branchId2: null})).resolves.toBe(rows);
    expect(all).toHaveBeenCalledWith(handle, 'company', HOSP_KIND, ['company', null, null]);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('routes the POS daily branch read through one native owner kind', async () => {
    const {PosDayOrganizationFacts} = await import('@erpx/organization-server/adapters/pos-daily-facts');
    const source = read('pos-daily-facts.ts');
    expect(source).not.toContain(POS_SQL);
    expect(source).not.toContain('nodeKindByIdCompany');
    expect(source).toContain(`'${POS_KIND}'`);
    one.mockClear();
    const handle = db();
    const row = {id: 'branch-1'} as never;
    one.mockResolvedValueOnce(row);
    await expect(PosDayOrganizationFacts(handle).readOrganizationNodes1({branch: 'branch-1', companyId: 'company'})).resolves.toBe(row);
    one.mockResolvedValueOnce(null as never);
    await expect(PosDayOrganizationFacts(handle).readOrganizationNodes1({branch: 'branch-1', companyId: 'company'})).resolves.toBeNull();
    expect(one.mock.calls).toEqual([
      [handle, 'company', POS_KIND, ['branch-1', 'company']],
      [handle, 'company', POS_KIND, ['branch-1', 'company']],
    ]);
    expect(handle.prepare).not.toHaveBeenCalled();
  });

  it('pins the byte-identical SQL now owned by the Rust registry', () => {
    expect(sha(HOSP_SQL)).toBe('f936546bdb5d2577cb2337b537819fce96ff27046406efc221d41648449e992f');
    expect(sha(POS_SQL)).toBe('3d8a8b9f088187dc22d4dcd84d7787181be1e747c0ad49b7b0e0e107eb196986');
    const registry = read('organization_owner_write.rs');
    expect(registry).toContain(`pub const ORG_READ_PMS_HOSPITALITY_BRANCHES: &str = "${HOSP_KIND}";`);
    expect(registry).toContain(`    ORG_READ_PMS_HOSPITALITY_BRANCHES,\n`);
    expect(registry).toContain(`        ORG_READ_PMS_HOSPITALITY_BRANCHES => {\n            "${HOSP_SQL}"\n        }`);
    expect(registry).toContain(`pub const ORG_READ_BRANCH_BY_ID_COMPANY: &str = "${POS_KIND}";`);
    expect(registry).toContain(`    ORG_READ_BRANCH_BY_ID_COMPANY,\n`);
    expect(registry).toContain(`        ORG_READ_BRANCH_BY_ID_COMPANY => {\n            "${POS_SQL}"\n        }`);
  });
});
