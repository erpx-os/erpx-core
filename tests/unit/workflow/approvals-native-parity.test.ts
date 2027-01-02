import { readFile } from 'node:fs/promises';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const read = (rel: string) => readFile(new URL(`../../../${rel}`, import.meta.url), 'utf8');
/** Collapse line-continued Rust string literals and whitespace runs. */
const flat = (src: string) => src.replace(/\\\n\s*/g, ' ').replace(/\s+/g, ' ');

/** Independent TS contract: `a.*` columns (baseline + insertion_order) then
 * the LEFT JOINed current-step approver. */
const TS_QUEUE_FIELDS = [
  'id', 'company_id', 'branch_id', 'department_id', 'record_type', 'record_id',
  'phase', 'cycle', 'requester_user_id', 'assignee_user_id', 'state',
  'current_step', 'blocked_reason', 'version', 'created_at', 'updated_at',
  'insertion_order', 'approver_user_id',
];
const EXPECTED_MISSING_FROM_OVERSIGHT = [
  'phase', 'cycle', 'requester_user_id', 'assignee_user_id', 'current_step',
  'updated_at', 'insertion_order', 'approver_user_id',
];

function quotedList(src: string, marker: string): string[] {
  const start = src.indexOf(marker);
  expect(start, marker).toBeGreaterThanOrEqual(0);
  const block = src.slice(start, src.indexOf('];', start));
  return [...block.matchAll(/"([a-z_]+)"/g)].map((m) => m[1]);
}

describe('approvals native parity (W11)', () => {
  it('staff queue fields are TS-identical and oversight lacks exactly eight', async () => {
    const domain = await read('modules/workflow/server/src/domain/staff_approvals.rs');
    expect(quotedList(domain, 'STAFF_APPROVAL_QUEUE_FIELDS')).toEqual(TS_QUEUE_FIELDS);
    expect(quotedList(domain, 'OVERSIGHT_APPROVAL_QUEUE_FIELDS')).toEqual([
      'id', 'company_id', 'branch_id', 'department_id', 'record_type',
      'record_id', 'state', 'blocked_reason', 'version', 'created_at',
    ]);
    const missing = TS_QUEUE_FIELDS.filter(
      (f) => !quotedList(domain, 'OVERSIGHT_APPROVAL_QUEUE_FIELDS').includes(f),
    );
    expect(missing).toEqual(EXPECTED_MISSING_FROM_OVERSIGHT);

    // The oversight struct really carries only that subset.
    const oversight = await read('modules/workflow/server/src/domain/approval_oversight.rs');
    const struct = oversight.match(/pub struct ApprovalQueueRow \{([^}]+)\}/)?.[1] ?? '';
    const fields = [...struct.matchAll(/pub (\w+):/g)].map((m) => m[1]);
    expect(fields).toEqual(quotedList(domain, 'OVERSIGHT_APPROVAL_QUEUE_FIELDS'));
  });

  it('queue SELECT semantics match the TS statement (beta filter, order, limit)', async () => {
    const wave3 = flat(await read('modules/workflow/server/src/domain/workflow_wave3.rs'));
    const postgres = flat(
      await read('modules/workflow/server/src/adapters/staff_approvals_postgres.rs'),
    );
    for (const fragment of [
      'LEFT JOIN approval_steps s ON s.instance_id=a.id AND s.ordinal=a.current_step',
      "?=0 OR a.record_type='expense'",
      "a.state IN ('pending','blocked')",
      'ORDER BY a.created_at LIMIT 250',
    ]) {
      expect(wave3).toContain(fragment);
    }
    for (const fragment of [
      'LEFT JOIN approval_steps s ON s.instance_id=a.id AND s.ordinal=a.current_step',
      "($2=0 OR a.record_type='expense')",
      "a.state IN ('pending','blocked')",
      'ORDER BY a.created_at LIMIT 250',
      's.approver_user_id FROM approval_instances a',
    ]) {
      expect(postgres).toContain(fragment);
    }
    // Oversight ordering/limit deliberately differs; it is not reused here.
    const oversightPg = flat(
      await read('modules/workflow/server/src/adapters/approval_oversight_postgres.rs'),
    );
    expect(oversightPg).toContain('ORDER BY created_at DESC,insertion_order DESC LIMIT $3');
  });

  it('browser routes and the {data} envelope match TS, with no oversight shape', async () => {
    const http = await read('modules/workflow/server/src/adapters/staff_approvals_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/approvals"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/approvals/{*path}"');
    expect(http).toContain('{"data": self.data}');
    const code = http.split('#[cfg(test)]')[0].split('\n').filter((line) => !line.trimStart().startsWith('//!')).join('\n');
    expect(code).not.toContain('evaluatedAt');
    expect(code).not.toContain('"approvals":');
    expect(code).not.toContain('"context":');
    const flatHttp = flat(http);
    expect(flatHttp).toContain('"COMMAND_KEY_REQUIRED", "Idempotency-Key is required."');
    expect(flatHttp).toContain('"INVALID_JSON", "Use valid JSON."');
    expect(flatHttp).toContain('"ORIGIN_FORBIDDEN", "Use the application origin."');
  });

  it('reroute codes, bounds and result shape mirror TS on both sides', async () => {
    const domain = await read('modules/workflow/server/src/domain/staff_approvals.rs');
    const tsApp = await read('modules/workflow/server/src/application/approvals.ts');
    const tsApi = await read('modules/work-projection/server/src/application/staff-api.ts');
    for (const code of [
      'LEGAL_OWNER_REQUIRED', 'APPROVAL_NOT_PENDING', 'APPROVAL_STEP_MISSING',
      'INDEPENDENT_HR_REQUIRED', 'SELF_APPROVAL', 'APPROVER_INELIGIBLE',
      'NATIVE_APPROVAL_REVISION_REQUIRED',
    ]) {
      expect(domain).toContain(code);
    }
    for (const code of ['LEGAL_OWNER_REQUIRED', 'APPROVAL_NOT_PENDING', 'APPROVAL_STEP_MISSING', 'INDEPENDENT_HR_REQUIRED', 'SELF_APPROVAL', 'APPROVER_INELIGIBLE']) {
      expect(tsApp).toContain(code);
    }
    expect(tsApi).toContain('z.string().trim().min(3).max(2000)');
    expect(tsApi).toContain('z.number().int().positive()');
    expect(domain).toContain('"String must contain at most 2000 character(s)"');
    expect(domain).toContain('"instanceId": instance.id');
    expect(tsApp).toContain('instanceId: id');
    for (const state of ['pending_approval', 'in_review', 'pending_authorization', 'pending_hr', 'pending_verification']) {
      expect(domain).toContain(`"${state}"`);
    }
  });
});

describe('staff company authority assertion registration', () => {
  const CONDITION = "EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)";
  const VALUES = ['assignment-1', 'company-1', 'organization.manage', 1000, 2000];
  const db = {} as SqlDatabase;

  it('plans the registered identity staff company authority guard', () => {
    const descriptor = assertionPlan(db, 'command-1', 'company-authority', { sql: CONDITION, values: VALUES }) as unknown as { kind: string; values: readonly unknown[] };
    expect(descriptor.kind).toBe('wf_native_command_assertions_3');
    expect(descriptor.values).toEqual(['command-1', 'company-authority', ...VALUES, 'identity.staff_company_authority_guard']);
  });

  it('plans the wrapped registered guard through the same identifier', () => {
    const sql = `INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (${CONDITION}) THEN 1 ELSE 0 END)`;
    const descriptor = assertionPlan(db, 'command-1', 'company-authority', { sql, values: VALUES }) as unknown as { values: readonly unknown[] };
    expect(descriptor.values.at(-1)).toBe('identity.staff_company_authority_guard');
  });

  it('still rejects an unknown assertion condition', () => {
    let caught: unknown;
    try {
      assertionPlan(db, 'command-1', 'company-authority', { sql: 'EXISTS(SELECT 1 FROM assignments WHERE id=?)', values: ['assignment-1'] });
    } catch (error) {
      caught = error;
    }
    expect(caught).toMatchObject({ status: 422, code: 'WORKFLOW_COMMAND_ASSERTION_UNKNOWN' });
  });
});

describe('payroll review guard assertion registration', () => {
  const db = {} as SqlDatabase;
  const cases: ReadonlyArray<readonly [string, string, readonly unknown[], string]> = [
    ['mapping-review', 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "pay_group_id", "chart_id", "accounts_json", "status", "version", "created_by", "approved_by", "created_at", "updated_at" FROM hr_payroll_account_mappings) hr_payroll_account_mappings WHERE id=? AND company_id=? AND status=\'draft\' AND version=? AND NOT iam_same_person(created_by,?,company_id))', ['mapping-1', 'company-1', 1, 'user-1'], 'identity.payroll_mapping_review_guard'],
    ['run', 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "pay_group_id", "country_pack_id", "period_start", "period_end", "pay_date", "currency", "mode", "status", "revision", "totals_json", "input_digest", "error_message", "version", "created_by", "approved_by", "posted_by", "created_at", "updated_at", "scope_engagement_id", "submitted_by", "submitted_digest", "submitted_at", "adjustment_of_run_id" FROM hr_payroll_runs) hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status=\'in_review\' AND submitted_by IS NOT NULL AND NOT iam_same_person(submitted_by,?,company_id) AND submitted_digest=input_digest AND input_digest IS NOT NULL)', ['run-1', 'company-1', 1, 'user-1'], 'identity.payroll_run_review_guard'],
    ['batch-version', 'EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "source_type", "source_id", "currency", "status", "format_code", "file_key", "file_checksum", "total_minor", "version", "created_by", "approved_by", "exported_at", "created_at", "updated_at", "bank_account_id", "retry_requested_by" FROM hr_payment_batches) hr_payment_batches WHERE id=? AND company_id=? AND version=? AND status=\'draft\' AND NOT iam_same_person(COALESCE(retry_requested_by,created_by),?,company_id))', ['batch-1', 'company-1', 1, 'user-1'], 'identity.payroll_batch_review_guard'],
  ];

  it.each(cases)('plans %s through %s', (step, sql, values, identifier) => {
    const descriptor = assertionPlan(db, 'command-1', step, { sql, values }) as unknown as { kind: string; values: readonly unknown[] };
    expect(descriptor.kind).toBe('wf_native_command_assertions_3');
    expect(descriptor.values).toEqual(['command-1', step, ...values, identifier]);
  });

  it('plans the wrapped mapping review guard through the same identifier', () => {
    const [, sql, values] = cases[0]!;
    const wrapped = `INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (${sql}) THEN 1 ELSE 0 END)`;
    const descriptor = assertionPlan(db, 'command-1', 'mapping-review', { sql: wrapped, values }) as unknown as { values: readonly unknown[] };
    expect(descriptor.values.at(-1)).toBe('identity.payroll_mapping_review_guard');
  });
});

describe('marketing guard assertion registration', () => {
  const db = {} as SqlDatabase;
  const cases: ReadonlyArray<readonly [string, readonly unknown[], string]> = [
    ['EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)', ['asset-1', 'company-1', 1], 'marketing.marketing_guard_attachment_asset_version'],
    ['EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=? AND version=?)', ['campaign-1', 'company-1', 1], 'marketing.marketing_guard_attachment_campaign_version'],
    ["EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)", ['asset-1', 'company-1', 1], 'marketing.marketing_guard_form_content_exists'],
    ["EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)))", ['assignment-1'], 'marketing.marketing_guard_module_member_exists'],
    ['(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'records.review\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=marketing_file_review.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'commerce.approve\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=marketing_file_review.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review)', ['assignment-1', 'user-1', 'owner', 'assignment-1', 'user-1', 'owner', 'company-1', 'branch-1', 'department-1'], 'marketing.marketing_guard_attachment_reviewer'],
    ['(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,\'records.write\')\n    AND (g.scope_kind=\'holding\' OR g.scope_kind=\'branch\' AND g.scope_node_id=marketing_file_scope.branch_id OR g.scope_kind=\'department\' AND g.scope_node_id=marketing_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_scope)', ['assignment-1', 'user-1', 'owner', 'company-1', 'branch-1', 'department-1'], 'marketing.marketing_guard_file_authority'],
    ["(SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_assets source WHERE source.id=? AND source.company_id=?)::jsonb=?::jsonb", ['asset-1', 'company-1', 'witness'], 'marketing.attachment_source_asset_witness_guard'],
    ["(SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?)::jsonb=?::jsonb", ['campaign-1', 'company-1', 'witness'], 'marketing.attachment_source_campaign_witness_guard'],
  ];

  it.each(cases)('plans %s', (sql, values, identifier) => {
    const descriptor = assertionPlan(db, 'command-1', 'attachment-owner-0', { sql, values }) as unknown as { kind: string; values: readonly unknown[] };
    expect(descriptor.kind).toBe('wf_native_command_assertions_3');
    expect(descriptor.values).toEqual(['command-1', 'attachment-owner-0', ...values, identifier]);
  });
});
