import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';

vi.mock('server-only', () => ({}));

import { PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r19-sources';
import { expenseRouteChecks } from '../../../modules/people-payroll/server/src/adapters/expense-routing';
import { routeCheckAssertion } from '../../../modules/workflow/server/src/adapters/command-assertions';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

// Closed ROUTE_CHECK_CONDITIONS in the Workflow Rust planner
// (modules/workflow/server/src/domain/workflow_wave3.rs), byte lengths
// 88/407/377/81. This producer emits #1/#2 via the department guards and
// #4 via the engagement guard; #3 is the Operations head join, not emitted
// here.
const POLICY_CHECK = 'EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)';
const ENGAGEMENT_BY_COMPANY = 'EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status=\'active\')';
const ENGAGEMENT_CHECK = "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')";
const UNKNOWN_CHECK = 'EXISTS(SELECT 1 FROM hr_people WHERE user_id=?)';

// The authority-snapshot guard native returned by expenseAuthoritySnapshot:
// {snapshot,args,guard}, deliberately no query.
const authorityGuard = {
  native: {
    snapshot: 'snapshot-1',
    args: ['company-1', 'company-1', 'company-1', 'company-1', 'company-1', 'company-1', 'company-1', 'snapshot-1'],
    guard: () => { throw new Error('guard statement must not be staged as a route check'); },
  },
};

const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;

describe('expense-routing route checks (OCW937)', () => {
  it('emits the engagement guard byte-identical to the closed Rust condition', () => {
    expect(PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL).toBe(ENGAGEMENT_CHECK);
    const rust = readFileSync(new URL('../../../modules/workflow/server/src/domain/workflow_wave3.rs', import.meta.url), 'utf8');
    for (const condition of [POLICY_CHECK, ENGAGEMENT_BY_COMPANY, ENGAGEMENT_CHECK])
      expect(rust).toContain(condition.replaceAll('"', '\\"'));
    expect(rust).toContain('WF_NATIVE_ROUTE_CHECK_ASSERTION');
    // Producer site keeps the exact bind order consumed downstream.
    const src = readFileSync(new URL('../../../modules/people-payroll/server/src/adapters/expense-routing.ts', import.meta.url), 'utf8');
    expect(src).toContain('query: PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL, args: [staff.engagement_id, staff.engagement_version]');
  });

  it('keeps closed {query,args} guards byte-identical and in producer order', () => {
    const checks = expenseRouteChecks([
      authorityGuard,
      { native: { query: POLICY_CHECK, args: ['policy-1', 'company-1', 3] } },
      { native: { query: ENGAGEMENT_BY_COMPANY, args: ['engagement-1', 'company-1', 2] } },
      { native: { query: ENGAGEMENT_CHECK, args: ['engagement-2', 5] } },
    ]);
    expect(checks).toEqual([
      { query: POLICY_CHECK, args: ['policy-1', 'company-1', 3] },
      { query: ENGAGEMENT_BY_COMPANY, args: ['engagement-1', 'company-1', 2] },
      { query: ENGAGEMENT_CHECK, args: ['engagement-2', 5] },
    ]);
  });

  it('stops mapping the query-less authority-snapshot guard into checks', () => {
    // Semantics: previously guard.native was cast straight into checks, so
    // this guard staged [key, step, ...snapshotArgs, undefined]; the Rust
    // route-check planner rejects a non-string selector, failing every such
    // commit closed regardless of snapshot state. It is now dropped.
    expect(expenseRouteChecks([authorityGuard])).toEqual([]);
    expect(expenseRouteChecks(undefined)).toEqual([]);
    expect(expenseRouteChecks([])).toEqual([]);
  });

  it('drops malformed natives but keeps a non-closed {query,args} (fails closed downstream)', () => {
    const checks = expenseRouteChecks([
      { native: 'authority-guard' },
      { native: null },
      { native: { query: 42, args: [] } },
      { native: { query: '', args: [] } },
      { native: { query: UNKNOWN_CHECK, args: 'not-an-array' } },
      { native: { query: UNKNOWN_CHECK, args: ['user-1'] } },
    ] as Parameters<typeof expenseRouteChecks>[0]);
    expect(checks).toEqual([{ query: UNKNOWN_CHECK, args: ['user-1'] }]);
  });

  it('copies args so checks never alias a guard native', () => {
    const native = { query: ENGAGEMENT_CHECK, args: ['engagement-1', 1] as (string | number)[] };
    const checks = expenseRouteChecks([{ native }]);
    expect(checks).toEqual([{ query: ENGAGEMENT_CHECK, args: ['engagement-1', 1] }]);
    expect(checks[0]).not.toBe(native);
    expect(checks[0].args).not.toBe(native.args);
  });

  it('stages kept checks through the typed workflow routeCheckAssertion descriptor', () => {
    for (const check of expenseRouteChecks([
      authorityGuard,
      { native: { query: ENGAGEMENT_CHECK, args: ['engagement-2', 5] } },
    ])) {
      const stmt = routeCheckAssertion(db, 'key-1', 'route-snapshot-0', check) as unknown as { kind: string; values: unknown[] };
      expect(stmt.kind).toBe('wf_native_route_check_assertion');
      expect(stmt.values).toEqual(['key-1', 'route-snapshot-0', 'engagement-2', 5, ENGAGEMENT_CHECK]);
    }
  });

  it('no longer blind-casts guard natives into ApprovalRoute checks', () => {
    const src = readFileSync(new URL('../../../modules/people-payroll/server/src/adapters/expense-routing.ts', import.meta.url), 'utf8');
    expect(src).not.toContain('plan.guards.map(guard => guard.native as');
    expect(src).toContain('checks: expenseRouteChecks(plan.guards)');
  });
});
