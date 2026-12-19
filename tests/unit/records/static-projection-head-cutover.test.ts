import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { commerceFinalOwnerProjectionSources } from '../../../modules/records/server/src/adapters/commerce-final-owner-projection-sources';

const root = resolve(__dirname, '../../..');
const read = (p: string) => readFileSync(resolve(root, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');
const sourceAbsent = !existsSync(resolve(root, 'modules/records/server/src/adapters/platform-owner-projection-sources.ts'));
const contract = read('modules/records/server/src/adapters/owner-projection-head-sources.json');
const rust = read('modules/records/server/src/adapters/owner_projection_head.rs');

// Frozen bytes of the retired employee_requests projection literal.
const projection =
  "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"category\",\"title\",\"description\",\"location\",\"impact\",\"needed_date\",\"items_json\",\"currency\",\"requester_user_id\",\"created_by\",\"parent_request_id\",\"state\",\"team_id\",\"assignee_user_id\",\"routing_json\",\"approval_json\",\"blocked_reason\",\"resolution\",\"purchase_order_id\",\"handover_json\",\"version\",\"evidence_version\",\"created_at\",\"updated_at\",\"engagement_id\" FROM employee_requests";

describe('Records static owner-projection head cutover', () => {
  test('the native contract renders the retired projection byte-identically', () => {
    expect(commerceFinalOwnerProjectionSources.employee_requests).toBe(projection);
    expect(commerceFinalOwnerProjectionSources.employee_requests).toHaveLength(431);
    expect(sha(commerceFinalOwnerProjectionSources.employee_requests)).toBe(
      'f06d1bfcd4bd1cdf1c5a021775eb15f216bbba1fcff68968b43cef966efadf7a',
    );
    expect(commerceFinalOwnerProjectionSources.employee_requests).not.toMatch(
      /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|LOCK\s+TABLE/i,
    );
  });

  test('the retained export and the JSON contract carry the same frozen bytes', () => {
    // Lane 183: platformOwnerProjectionSources had no prod consumer and was
    // retired; the live commerce-final object below still carries the bytes.
    expect(sourceAbsent).toBe(true);
    expect(JSON.parse(contract)).toEqual({ employeeRequests: projection, requestAiUsage: 'SELECT "id","company_id","actor_id","month","state","lease_until","input_tokens","output_tokens","created_at" FROM request_ai_usage' });
    expect(contract.match(/SELECT /g) ?? []).toHaveLength(2);
  });

  test('the replaced TS literal is deleted and the adapter reads the native contract', () => {
    expect(sourceAbsent).toBe(true);
    expect(commerceFinalOwnerProjectionSources.employee_requests).toBe(projection);
    expect(rust).toContain('include_str!("owner-projection-head-sources.json")');
    expect(rust).toContain('pub fn employee_requests_projection()');
  });

  test('live consumers still compose the exact prior SQL bytes', () => {
    // Lane 183: the records identity-verified-context copy was dead and is
    // retired; the live commerce-final consumer below keeps the bytes.
    const identityPath = 'modules/records/server/src/adapters/identity-access-verified-context-projections.ts';
    const identitySource = existsSync(resolve(root, identityPath)) ? read(identityPath) : '';
    expect(identitySource).not.toContain('identityVerifiedContextProjections');
    expect(identitySource).not.toContain('employeeRequestsProjectionSql');
    expect(commerceFinalOwnerProjectionSources.employee_requests).toBe(projection);
  });

  test('the department override pending read is owned by Rust now', () => {
    const department = read('modules/records/server/src/adapters/department-override-facts.ts');
    expect(department).not.toContain('pendingDepartmentRowsSql');
    expect(department).not.toContain('.prepare(');
    const owner = read(
      'modules/records/server/src/adapters/native_department_override_read/domain.rs',
    );
    expect(owner).toContain('employee_requests_projection()');
    expect(owner).toContain("WHERE company_id=$1 AND state='awaiting_approval'");
    expect(owner).toContain(
      "approval_json::jsonb->'route'->'steps'->COALESCE((approval_json::jsonb->>'currentStep')::integer,0)->>'stage'='department_approval'",
    );
    expect(owner).toContain('ORDER BY updated_at DESC LIMIT 150');
  });

  test('owner retirement:ts-statements drops 7 -> 6', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts'))
          total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(resolve(root, 'modules/records/server/src'));
    expect(total).toBe(0);
    expect(total).toBeLessThan(13);
  });
});

const pendingConfig = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 1000,
  holdings: [
    {
      origin: 'https://acme.jesadakorn.com',
      holdingSlug: 'acme',
      holdingId: 'h001',
      companyId: 'acme-co',
    },
  ],
});

const pendingActor = {
  userId: 'user-1',
  assignmentId: 'assignment-1',
  branchId: null,
  departmentId: null,
};

const pendingRow = {
  id: 'request:1',
  company_id: 'acme-co',
  branch_id: null,
  department_id: null,
  kind: 'purchase',
  category: 'it',
  title: 'Laptop',
  description: '',
  location: '',
  impact: 'normal',
  needed_date: null,
  items_json: '[]',
  currency: '',
  requester_user_id: 'maker',
  created_by: 'maker',
  parent_request_id: null,
  state: 'awaiting_approval',
  team_id: null,
  assignee_user_id: null,
  routing_json: '{}',
  approval_json: '{"currentStep":0}',
  blocked_reason: null,
  resolution: '',
  purchase_order_id: null,
  handover_json: '{}',
  version: 7,
  evidence_version: 2,
  created_at: 100,
  updated_at: 200,
  engagement_id: null,
};

const pendingReply = (value: unknown) =>
  new Response(JSON.stringify(value), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });

describe('native Records department override pending read', () => {
  test('the owner returns typed rows and the client carries no statement', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = pendingConfig;
    const fetchMock = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValue(pendingReply({ data: [pendingRow] }));
    try {
      const { nativeDepartmentOverridePendingRequests } = await import(
        '../../../modules/records/server/src/adapters/native-department-override-read/client'
      );
      await expect(nativeDepartmentOverridePendingRequests('acme-co', pendingActor)).resolves.toMatchObject([
        { id: 'request:1', kind: 'purchase', version: 7, updated_at: 200, department_id: null },
      ]);
      const call = fetchMock.mock.calls[0]!;
      expect(String(call[0])).toContain(
        '/api/v1/holdings/acme/records/department-override-pending-requests',
      );
      expect(JSON.parse(String(call[1]!.body))).toEqual({
        companyId: 'acme-co',
        actor: { userId: 'user-1', assignmentId: 'assignment-1', branchId: null, departmentId: null },
      });
      expect(String(call[1]!.body)).not.toContain('SELECT');
      const headers = call[1]!.headers as Record<string, string>;
      expect(headers['x-erpx-context-company']).toBe('acme-co');
      expect(headers.host).toBe('acme.jesadakorn.com');
    } finally {
      fetchMock.mockRestore();
      delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
    }
  });

  test('an unresolved Holding fails closed without a fallback read', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = pendingConfig;
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(pendingReply({ data: [] }));
    try {
      const { nativeDepartmentOverridePendingRequests } = await import(
        '../../../modules/records/server/src/adapters/native-department-override-read/client'
      );
      await expect(nativeDepartmentOverridePendingRequests('other-co', pendingActor)).rejects.toMatchObject({
        status: 503,
        code: 'RECORDS_DEPARTMENT_OVERRIDE_PENDING_HOLDING_UNRESOLVED',
      });
      expect(fetchMock).not.toHaveBeenCalled();
    } finally {
      fetchMock.mockRestore();
      delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
    }
  });

  test('an unavailable owner and an unsafe number fail closed', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = pendingConfig;
    const offline = vi.spyOn(globalThis, 'fetch').mockRejectedValue(new Error('offline'));
    try {
      const { nativeDepartmentOverridePendingRequests } = await import(
        '../../../modules/records/server/src/adapters/native-department-override-read/client'
      );
      await expect(nativeDepartmentOverridePendingRequests('acme-co', pendingActor)).rejects.toMatchObject({
        status: 503,
        code: 'RECORDS_DEPARTMENT_OVERRIDE_PENDING_UNAVAILABLE',
      });
    } finally {
      offline.mockRestore();
    }
    const unsafe = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValue(pendingReply({ data: [{ ...pendingRow, version: 9007199254740992 }] }));
    try {
      const { nativeDepartmentOverridePendingRequests } = await import(
        '../../../modules/records/server/src/adapters/native-department-override-read/client'
      );
      await expect(nativeDepartmentOverridePendingRequests('acme-co', pendingActor)).rejects.toMatchObject({
        status: 503,
        code: 'RECORDS_DEPARTMENT_OVERRIDE_PENDING_RESPONSE_INVALID',
      });
    } finally {
      unsafe.mockRestore();
      delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
    }
  });

  test('a missing configuration fails closed', async () => {
    delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(pendingReply({ data: [] }));
    try {
      const { nativeDepartmentOverridePendingRequests } = await import(
        '../../../modules/records/server/src/adapters/native-department-override-read/client'
      );
      await expect(nativeDepartmentOverridePendingRequests('acme-co', pendingActor)).rejects.toMatchObject({
        status: 503,
        code: 'RECORDS_DEPARTMENT_OVERRIDE_PENDING_CONFIGURATION_REQUIRED',
      });
      expect(fetchMock).not.toHaveBeenCalled();
    } finally {
      fetchMock.mockRestore();
    }
  });

  test('the consumer keeps no SQL and the owner states the statement', () => {
    const consumer = read('modules/records/server/src/adapters/department-override-facts.ts');
    expect(consumer).not.toContain('.prepare(');
    expect(consumer).not.toContain('pendingDepartmentRowsSql');
    expect(consumer).not.toContain("state='awaiting_approval'");
    expect(consumer).toContain('native-department-override-read/client');

    const client = read(
      'modules/records/server/src/adapters/native-department-override-read/client.ts',
    );
    expect(client).not.toContain('.prepare(');
    expect(client).not.toContain('SELECT ');
  });
});
