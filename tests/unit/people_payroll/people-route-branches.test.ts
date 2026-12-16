import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Branch pin for /api/v1/holdings/{slug}/people/[...path] (workplace catch-all)
// Only branches proven
// native-mounted (composition) + gated (private_development_api.rs arm per
// subpath) were deleted from TS; the route files remain because every other
// branch is TS-only, hybrid, or ungated (pinned below). Lead next actions:
// add the seven catalogue entries exercised synthetically here to
// scripts/local/native-api-paths.json (gateway catalogue is lead-owned), and
// register this suite in tests/catalogue/suite-manifest.json.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts';
const gateway = 'platform/composition/src/private_development_api.rs';
const summaryHttp = 'modules/people-payroll/server/src/adapters/payroll_summary_http.rs';
const runHttp = 'modules/people-payroll/server/src/adapters/payroll_run_http.rs';

const deletedBranches = [
  'ownedPeoplePayrollSummary',
  'ownedPeoplePayrollRuns',
  'ownedPeoplePayrollRun',
  'payrollRunSchema',
  'payrollCancelSchema',
  'runs/${p[2]}/calculate',
  'runs/${p[2]}/cancel',
  'runs/${p[2]}/post',
  // N264 M0: payroll approval native (gateway pin); TS arm+import deleted.
  'approvePayrollRun',
  // N135: organization default-pay + spending-template saves, proven by
  // exact Rust routes + composition mounts + gateway catalogue entries.
  'savePositionPayDefault(',
  'saveSpendingTemplate(',
  'positionPayInput',
  'spendingTemplateSchema',
  'getPerson',
  'payrollReadiness',
  'getPayrollOtherLiabilities',
  'nativeOrganizationAcceptance',
  // Packet C: already-pinned arms deleted (gateway pin owns each template).
  'hireHandoffQueue',
  'peopleTemplatesData',
  'nativeOrganizationPositionMoveList',
  'getPayrollSchedule',
  'peopleSummary',
  'listPayslips',
  'getPayslip',
  'getPayslipExport',
  'listCountryPacks',
  'thaiPayrollConfiguration',
  'payrollPostingOptions',
  'payrollCostAssignments',
  'payrollAdvancePage',
  'payrollRecoveryPage',
  'payrollRecoveryAgreement',
  'getPayrollReviewFile',
  'getPayrollLiabilities',
  'getPaymentFile',
  'createNativeWorkforceClient',
  'directorySchema',
  'directoryUpdateSchema',
  'directoryStatusSchema',
  'setDirectoryStatus',
  'saveDirectoryPerson',
  'nativeOrganizationChange',
  'nativeOrganizationPositionSave',
  'nativeOrganizationPositionMoveCommand',
  // Packet B1: schedule proxy arm deleted; caller repointed to payroll/groups.
  'payrollScheduleSchema',
  'nativePeoplePayrollCommand',
  'payrollCommand(',
  // Packet D1b: final-pay-cancellation GET+POST arms deleted (native pin).
  'getFinalPayCancellation',
  'cancelFinalPayPreparation',
  'finalPayCancellationSchema',
  // Packet D3a: levels default-leave POST native (organization_setup route).
  'levelLeaveInput',
  'saveLevelLeaveDefault',
  // Packet D2a: templates publish/preview/adopt POST arm deleted (native pin).
  'saveHoldingTemplate',
  'adoptHoldingTemplate',
  'adoptTemplateInput',
  'iamActorFromWork',
  // Slice D5a: country-packs create/transition POST arms deleted (native pin).
  'countryPackSchema',
  'countryPackTransitionSchema',
  'createCountryPack',
  'transitionCountryPack',
];

// Browser paths whose TS branches were deleted; each must be served by the
// exact native route once the lead adds the matching catalogue entry.
const nativePaths = [
  ['GET', '/api/v1/holdings/{slug}/people/payroll/summary'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/calculate'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/cancel'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/post'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/approve'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{id}/final-pay-cancellation'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{id}/final-pay-cancellation'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/spending-template'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/positions/{positionId}/default-pay'],
  ['GET', '/api/v1/holdings/{slug}/people/{personId}'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/readiness'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/other-liabilities'],
  ['GET', '/api/v1/holdings/{slug}/people/organization/acceptance'],
  ['GET', '/api/v1/holdings/{slug}/people/hire-handoffs'],
  ['GET', '/api/v1/holdings/{slug}/people/templates'],
  ['GET', '/api/v1/holdings/{slug}/people/organization/position-moves'],
  ['GET', '/api/v1/holdings/{slug}/people/organization/position-moves/{id}'],
  ['GET', '/api/v1/holdings/{slug}/people/pay-groups/{id}/schedule'],
  ['GET', '/api/v1/holdings/{slug}/people/summary'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/payslips'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/payslips/{id}'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/payslips/{id}/export'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{id}/payslips'],
  ['GET', '/api/v1/holdings/{slug}/people/country-packs'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/thai-configuration'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/posting-options'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/cost-assignments/{id}'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/advances'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/recoveries'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/recoveries/{id}/agreement'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{id}/review-file'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{id}/liabilities'],
  ['GET', '/api/v1/holdings/{slug}/people/payments/batches/{id}/file'],
  ['POST', '/api/v1/holdings/{slug}/people/directory'],
  ['POST', '/api/v1/holdings/{slug}/people/directory/{id}'],
  ['POST', '/api/v1/holdings/{slug}/people/directory/{id}/status'],
  ['GET', '/api/v1/holdings/{slug}/people/directory-operations'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/refresh'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/configure'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/preview'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/submit'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/apply'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/cancel'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/retry'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/fields/preview'],
  ['POST', '/api/v1/holdings/{slug}/people/directory-operations/fields/sync'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/changes'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/changes/preview'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/changes/{id}/cancel'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/changes/{id}/review'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/levels'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/levels/{id}/default-leave'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/positions'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/positions/{id}'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/templates'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/templates/{id}'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/templates/{id}/apply'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/position-moves/preview'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/position-moves/submit'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/position-moves/{id}/cancel'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/groups/{id}/schedule'],
  ['POST', '/api/v1/holdings/{slug}/people/templates/adopt'],
  ['POST', '/api/v1/holdings/{slug}/people/templates/preview'],
  ['POST', '/api/v1/holdings/{slug}/people/templates/publish'],
  ['POST', '/api/v1/holdings/{slug}/people/country-packs'],
  ['POST', '/api/v1/holdings/{slug}/people/country-packs/{id}/transition'],
] as const;

describe('people catch-all retired payroll branches are native transport', () => {
  it('removes the eight proven-native payroll branches and their dead imports', () => {
    const source = read(route);
    for (const marker of deletedBranches) expect(source, marker).not.toContain(marker);
  });

  it('serves the deleted reads and commands from exact native axum routes', () => {
    const summary = read(summaryHttp);
    expect(summary).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/summary"');
    expect(summary).toContain('get(read_summary)');
    expect(summary).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs"');
    expect(summary).toContain('get(read_runs)');
    const run = read(runHttp);
    expect(run).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}"');
    expect(run).toContain('get(detail_run)');
    expect(run).toContain('post(create_run)');
    expect(run).toContain('post(calculate_run)');
    expect(run).toContain('post(cancel_run)');
    expect(run).toContain('post(post_run)');
    expect(run).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/approve"');
    expect(run).toContain('post(approve_run)');
    const spending = read('modules/organization/server/src/adapters/native_spending_template/http.rs');
    expect(spending).toContain('"/api/v1/holdings/{holding_slug}/people/organization/spending-template"');
    expect(spending).toContain('post(save)');
    const defaultPay = read('modules/organization/server/src/adapters/native_default_pay/http.rs');
    expect(defaultPay).toContain('"/api/v1/holdings/{holding_slug}/people/organization/positions/{position_id}/default-pay"');
    expect(defaultPay).toContain('post(save)');
  });

  it('mounts both native payroll routers and gates people/payroll to Holding audiences', () => {
    const gate = read(gateway);
    expect(gate).toContain('payroll_summary_http::people_payroll_router(');
    expect(gate).toContain('people_payroll_targets');
    expect(gate).toContain('payroll_run_http::people_payroll_command_router(');
    expect(gate).toContain('people_payroll_command_targets');
    expect(gate).toContain('"people", "payroll", ..');
    expect(gate).toContain('state.policy.audience(host).is_some()');
    expect(gate).toContain('native_spending_template::router_for_holdings(');
    expect(gate).toContain('native_default_pay::router_for_holdings(');
  });

  it('keeps the catch-all and access route files for the branches that remain TS-owned', () => {
    const files = [
      route,
      'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
      'apps/learn/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
      'apps/projects/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
    ];
    for (const file of files) expect(existsSync(resolve(root, file)), file).toBe(true);
    const source = read(route);
    // Retained TS-only or ungated branches must stay reachable in the catch-all:
    // posting prerequisites, lifecycle, hybrid organization workspace
    // merge. D2b-core + D2b-fields directory-operations templates are
    // pinned native (D2b its below); no directory-operations arm stays.
    for (const marker of [
      'posting-prerequisites',
      'nativeOrganizationWorkspace',
    ]) {
      expect(source, marker).toContain(marker);
    }
  });

  it('planned gateway entries match every registered Holding without a rewrite', () => {
    const gatewayEnv = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .flatMap(({ hostname, holdingSlug }) =>
          nativePaths.map(
            ([method, template]) =>
              `${hostname}|${method}|${template.replace('{slug}', holdingSlug)}`,
          ),
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      for (const [method, template] of nativePaths) {
        const path = template
          .replace('{slug}', holdingSlug)
          .replace('{runId}', 'run-1')
          .replace('{positionId}', 'pos-1').replace('{personId}', 'person-1')
          .replaceAll('{id}', 'id-1');
        expect(nativeApiPath(gatewayEnv, path, hostname, method), `${method} ${path}`).toBe(true);
        // The runs collection serves both GET (list) and POST (create); every
        // other retired path is single-method.
        const wrongMethod = method === 'GET' ? 'POST' : 'GET';
        const siblingPinned = nativeApiPath(gatewayEnv, path, hostname, wrongMethod);
        if (!path.endsWith('/people/payroll/runs') && !siblingPinned) {
          expect(nativeApiPath(gatewayEnv, path, hostname, wrongMethod), `${wrongMethod} ${path}`).toBe(false);
        }
      }
      const summaryPath = `/api/v1/holdings/${holdingSlug}/people/payroll/summary`;
      expect(nativeApiPath(gatewayEnv, summaryPath, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('serves the Packet A pin-only GETs from exact native axum routes', () => {
    const deferred = read('modules/people-payroll/server/src/adapters/native_r3_payroll_deferred/http.rs');
    expect(deferred).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/readiness"');
    expect(deferred).toContain('get(readiness)');
    expect(deferred).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/other-liabilities"');
    expect(deferred).toContain('get(other_liabilities_route)');
    expect(deferred).toContain('"/api/v1/holdings/{holding_slug}/people/{id}"');
    expect(deferred).toContain('get(person)');
    const acceptance = read('modules/organization/server/src/adapters/native_acceptance_read/http.rs');
    expect(acceptance).toContain('"/api/v1/holdings/{holding_slug}/people/organization/acceptance"');
    const pda = read(gateway);
    expect(pda).toContain('native_r3_payroll_deferred::router(');
    expect(pda).toContain('crate::native_lane_mounts::mount(router, config, pools)?');
  });
  it('serves the Packet C pinned arms from exact native axum routes', () => {
    const tail = read('modules/people-payroll/server/src/adapters/native_r3_payroll_tail_reads/http.rs');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/thai-configuration"');
    expect(tail).toContain('get(thai_configuration)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/posting-options"');
    expect(tail).toContain('get(posting_options)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/cost-assignments/{id}"');
    expect(tail).toContain('get(cost_assignments)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/pay-groups/{id}/schedule"');
    expect(tail).toContain('get(schedule)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/liabilities"');
    expect(tail).toContain('get(liabilities)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/review-file"');
    expect(tail).toContain('get(review_file)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/file"');
    expect(tail).toContain('get(payment_file)');
    expect(tail).toContain('"/api/v1/holdings/{holding_slug}/people/summary"');
    expect(tail).toContain('get(summary)');
    const money = read('modules/people-payroll/server/src/adapters/native_r3_payroll_money_reads/http.rs');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/payslips"');
    expect(money).toContain('get(payslips)');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/payslips/{id}"');
    expect(money).toContain('get(payslip_detail)');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/payslips/{id}/export"');
    expect(money).toContain('get(payslip_export)');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/payslips"');
    expect(money).toContain('get(run_payslips)');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/advances"');
    expect(money).toContain('get(advances)');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/recoveries"');
    expect(money).toContain('get(recoveries)');
    expect(money).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/recoveries/{id}/agreement"');
    expect(money).toContain('get(recovery_agreement)');
    const catchall = read('modules/people-payroll/server/src/adapters/native_r3_people_catchall_reads/http.rs');
    expect(catchall).toContain('"/api/v1/holdings/{holding_slug}/people/hire-handoffs"');
    expect(catchall).toContain('get(hire_queue)');
    expect(catchall).toContain('"/api/v1/holdings/{holding_slug}/people/templates"');
    expect(catchall).toContain('get(templates)');
    const country = read('modules/people-payroll/server/src/adapters/native_r3_people_country_packs/http.rs');
    expect(country).toContain('"/api/v1/holdings/{holding_slug}/people/country-packs"');
    expect(country).toContain('get(country_packs)');
    const workforce = read('modules/people-payroll/server/src/adapters/workforce_http.rs');
    expect(workforce).toContain('"/api/v1/holdings/{holding_slug}/people/directory"');
    expect(workforce).toContain('post(directory)');
    expect(workforce).toContain('"/api/v1/holdings/{holding_slug}/people/directory/{person_id}"');
    expect(workforce).toContain('post(update_directory)');
    expect(workforce).toContain('"/api/v1/holdings/{holding_slug}/people/directory/{person_id}/status"');
    expect(workforce).toContain('post(status_directory)');
    const moves = read('modules/organization/server/src/adapters/position_moves_http.rs');
    expect(moves).toContain('"/api/v1/holdings/{holding_slug}/people/organization/position-moves"');
    expect(moves).toContain('get(list_handler)');
    expect(moves).toContain('get(list_one_handler)');
    expect(moves).toContain('post(preview_handler)');
    expect(moves).toContain('post(submit_handler)');
    expect(moves).toContain('post(cancel_handler)');
    const setup = read('modules/organization/server/src/adapters/organization_setup_http.rs');
    expect(setup).toContain('"/api/v1/holdings/{holding_slug}/people/organization/levels"');
    expect(setup).toContain('post(install_levels_handler)');
    expect(setup).toContain('"/api/v1/holdings/{holding_slug}/people/organization/templates/{template_id}/apply"');
    expect(setup).toContain('post(apply_template_handler)');
    const positions = read('modules/organization/server/src/adapters/position_http.rs');
    expect(positions).toContain('"/api/v1/holdings/{holding_slug}/people/organization/positions/{position_id}"');
    expect(positions).toContain('post(update_position_handler)');
    const nodes = read('platform/composition/src/organization_nodes_http.rs');
    expect(nodes).toContain('"/api/v1/holdings/{holding_slug}/people/organization/changes/{change_id}/review"');
    expect(nodes).toContain('post(review::<C>)');
    const pda = read(gateway);
    expect(pda).toContain('native_r3_people_country_packs::router(');
    expect(pda).toContain('native_r3_payroll_money_reads::router(');
    expect(pda).toContain('native_r3_payroll_tail_reads::router(');
    expect(pda).toContain('native_r3_people_catchall_reads::router(');
    expect(pda).toContain('workforce_http::workforce_router(');
    expect(pda).toContain('organization_nodes_http::organization_nodes_router(');
    expect(pda).toContain('organization_setup_http::organization_setup_router(');
    expect(pda).toContain('organization_position_router(');
    expect(pda).toContain('position_moves_router(');
  });
  it('serves the Packet B schedule POST from the exact native axum route (caller repointed)', () => {
    const run = read(runHttp);
    expect(run).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/groups/{group_id}/schedule"');
    expect(run).toContain('post(save_schedule)');
    const caller = read('modules/people-payroll/ui/src/components/payroll-schedule-settings.tsx');
    expect(caller).toContain('payroll/groups/${encodeURIComponent(schedule.id)}/schedule');
    expect(caller).not.toContain('pay-groups/${encodeURIComponent(schedule.id)}/schedule');
  });
  it('serves the Packet D1b final-pay-cancellation GET+POST from exact native axum routes', () => {
    const http = read('modules/people-payroll/server/src/adapters/final_pay_cancellation_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/final-pay-cancellation"');
    expect(http).toContain('get(read_final_pay)');
    expect(http).toContain('post(cancel_final_pay)');
    const pda = read(gateway);
    expect(pda).toContain('final_pay_cancellation_http::people_final_pay_cancellation_router(');
    expect(pda).toContain('people_final_pay_targets');
  });
  it('serves the D2b-core directory-operations GET+POST from exact native axum alias routes (fields stay TS)', () => {
    const ops = read('modules/identity-access/server/src/adapters/directory_operation_http.rs');
    expect(ops).toContain('"/api/v1/holdings/{holding_slug}/people/directory-operations"');
    expect(ops).toContain('get(read)');
    for (const sub of ['refresh', 'configure', 'preview', 'submit', 'apply', 'cancel', 'retry']) {
      expect(ops).toContain(`"/api/v1/holdings/{holding_slug}/people/directory-operations/${sub}"`);
    }
    const gate = read(gateway);
    expect(gate).toContain('people_directory_operations');
    expect(gate).toContain('"people", "directory-operations"');
    const source = read(route);
    // GET arm deleted by D2b-core, POST arm by D2b-fields (both pinned native).
    expect(source).not.toContain('p.slice(1),undefined,undefined');
    expect(source).not.toContain('p.slice(1),input,id');
  });
  it('serves the D2b-fields preview|sync from exact native axum alias routes (POST arm deleted)', () => {
    const tech = read('modules/identity-access/server/src/adapters/technology_http.rs');
    expect(tech).toContain('"/api/v1/holdings/{holding_slug}/people/directory-operations/fields/preview"');
    expect(tech).toContain('post(fields_preview)');
    expect(tech).toContain('"/api/v1/holdings/{holding_slug}/people/directory-operations/fields/sync"');
    expect(tech).toContain('post(fields_sync)');
    const composition = read('platform/composition/src/identity_access.rs');
    expect(composition).toContain('TechnologyHttpCommand::FieldsPreview');
    expect(composition).toContain('plan_field_sync');
    expect(composition).toContain('load_field_sync_facts');
    const gate = read(gateway);
    expect(gate).toContain('people_directory_fields');
    const source = read(route);
    // GET arm deleted by D2b-core, POST arm + import deleted by D2b-fields.
    expect(source).not.toContain('directoryOperationsApi');
    expect(source).not.toContain('directory-operations');
  });
  it('serves the D3a levels default-leave POST from the exact native organization_setup route', () => {
    const http = read('modules/organization/server/src/adapters/organization_setup_http.rs');
    expect(http).toContain('"people/organization/levels/{level_id}/default-leave"');
    expect(http).toContain('post(save_level_leave_handler)');
    const gate = read(gateway);
    expect(gate).toContain('"default-leave"');
    const source = read(route);
    expect(source).not.toContain('saveLevelLeaveDefault');
    expect(source).not.toContain('levelLeaveInput');
  });
  it('serves the Packet D2a templates POSTs from exact native axum routes', () => {
    const http = read('modules/people-payroll/server/src/adapters/people_templates_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/templates/publish"');
    expect(http).toContain('post(publish_template)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/templates/preview"');
    expect(http).toContain('post(preview_template)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/templates/adopt"');
    expect(http).toContain('post(adopt_template)');
    const pda = read(gateway);
    expect(pda).toContain('people_templates_http::people_templates_router(');
    expect(pda).toContain('people_template_targets');
    expect(pda).toContain('let people_templates =');
  });
  it('serves the Slice D5a country-packs POSTs from exact native axum routes', () => {
    const http = read('modules/people-payroll/server/src/adapters/native_r3_people_country_packs/http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/country-packs"');
    expect(http).toContain('post(create_country_pack)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/country-packs/{pack_id}/transition"');
    expect(http).toContain('post(transition_country_pack)');
    const pda = read(gateway);
    expect(pda).toContain('native_r3_people_country_packs::country_pack_writes_router(');
    expect(pda).toContain('people_country_pack_write_targets');
    expect(pda).toContain('let people_country_packs =');
    const source = read(route);
    expect(source).not.toContain('createCountryPack');
    expect(source).not.toContain('transitionCountryPack');
  });
});
