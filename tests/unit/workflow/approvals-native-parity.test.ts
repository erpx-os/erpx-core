import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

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
