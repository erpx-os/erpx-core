import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';

vi.mock('server-only', () => ({}));

import { staffRouteChecks } from '../../../modules/operations/server/src/adapters/staff-policy';
import { routeCheckAssertion } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { StaffPerson } from '@erpx/operations-server/domain/staff-policy';

// Closed ROUTE_CHECK_CONDITIONS in the Workflow Rust planner
// (modules/workflow/server/src/domain/workflow_wave3.rs:73-78), byte
// lengths 88/407/377/81. This producer emits #2 (engagement by Company)
// and #3 (department-head join); #1 and #4 are not emitted here.
const ENGAGEMENT_CHECK = 'EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status=\'active\')';
const HEAD_CHECK = 'EXISTS(SELECT 1 FROM (SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads) h JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status=\'active\')';

const person = (engagement_id: string, engagement_version: number) =>
  ({ engagement_id, engagement_version }) as unknown as StaffPerson;

const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;

describe('operations staff-policy route checks (OCW946)', () => {
  it('emits the head join then each engagement, byte-identical to the closed Rust conditions', () => {
    const checks = staffRouteChecks(
      [person('engagement-1', 2), person('engagement-2', 5)],
      'company-1',
      { departmentId: 'department-1', version: 4 },
    );
    expect(checks).toEqual([
      { query: HEAD_CHECK, args: ['department-1', 'company-1', 4] },
      { query: ENGAGEMENT_CHECK, args: ['engagement-1', 'company-1', 2] },
      { query: ENGAGEMENT_CHECK, args: ['engagement-2', 'company-1', 5] },
    ]);
    expect(HEAD_CHECK).toHaveLength(377);
    expect(ENGAGEMENT_CHECK).toHaveLength(407);
    for (const check of checks!)
      expect(check.query.match(/\?/g)).toHaveLength(check.args.length);
  });

  it('keeps the leave-route shape without a head and the empty shapes byte-identical', () => {
    expect(staffRouteChecks([person('engagement-1', 2)], 'company-1')).toEqual([
      { query: ENGAGEMENT_CHECK, args: ['engagement-1', 'company-1', 2] },
    ]);
    expect(staffRouteChecks([], 'company-1')).toEqual([]);
    expect(staffRouteChecks([], 'company-1', { departmentId: 'department-1', version: 4 })).toEqual([
      { query: HEAD_CHECK, args: ['department-1', 'company-1', 4] },
    ]);
  });

  it('byte-matches the closed ROUTE_CHECK_CONDITIONS entries in Rust order', () => {
    const rust = readFileSync(new URL('../../../modules/workflow/server/src/domain/workflow_wave3.rs', import.meta.url), 'utf8')
      .replaceAll('\\"', '"');
    for (const condition of [ENGAGEMENT_CHECK, HEAD_CHECK])
      expect(rust).toContain(condition);
    expect(rust).toContain('WF_NATIVE_ROUTE_CHECK_ASSERTION');
    expect(rust).toContain('ROUTE_CHECK_CONDITIONS');
    // Closed-set order is engagement-by-Company (#2) before head join (#3).
    expect(rust.indexOf(ENGAGEMENT_CHECK)).toBeLessThan(rust.indexOf(HEAD_CHECK));
  });

  it('stages emitted checks through the typed workflow routeCheckAssertion descriptor', () => {
    const checks = staffRouteChecks(
      [person('engagement-1', 2)],
      'company-1',
      { departmentId: 'department-1', version: 4 },
    )!;
    checks.forEach((check, index) => {
      const stmt = routeCheckAssertion(db, 'key-1', `route-snapshot-${index}`, check) as unknown as { kind: string; values: unknown[] };
      expect(stmt.kind).toBe('wf_native_route_check_assertion');
      expect(stmt.values).toEqual(['key-1', `route-snapshot-${index}`, ...check.args, check.query]);
    });
  });

  it('wires the application port to the named producer with one rendering per condition', () => {
    const src = readFileSync(new URL('../../../modules/operations/server/src/adapters/staff-policy.ts', import.meta.url), 'utf8');
    expect(src).toContain('routeChecks: staffRouteChecks');
    expect(src.match(/operationsJoinSourceExists\(/g)).toHaveLength(1);
    expect(src.match(/operationsOwnerVersionExists\(/g)).toHaveLength(1);
    // Conditions stay rendered from the owner projections, never inlined.
    expect(src).not.toContain(HEAD_CHECK);
    expect(src).not.toContain(ENGAGEMENT_CHECK);
    expect(src).toContain('routeCheckAssertion');
  });
});
