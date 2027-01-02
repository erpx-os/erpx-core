import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { nativeLane28ExceptionCandidates } from '../../../modules/operations/server/src/adapters/native-lane-28/client';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** The command-receipt version guard was the last owner-local fixed-SQL family
 *  whose only production caller had already moved to the native command-plan
 *  registry. Its TS literal is retired here; the native plan keeps the exact
 *  predicate bytes. */
const retiredArms = [
  "receipt.record_id=t.id AND receipt.operation IN ('task.complete','task.approve','task.cancel')",
  "receipt.operation='routine.schedule.end' AND receipt.record_id=s.id",
  "receipt.result_json::jsonb->>'state'",
  "(receipt.result_json::jsonb->>'version')::bigint<=",
] as const;

describe('operations read-tail r10 receipt-guard retirement', () => {
  it('removes the dead owner-local helper with no TypeScript fallback', async () => {
    const files = await readdir(adapters);
    expect(files).not.toContain('operations-receipt-version-exists.ts');
    const sources = await Promise.all(files.filter(f => f.endsWith('.ts')).map(f => read(f)));
    for (const source of sources) {
      expect(source).not.toContain('operationsReceiptVersionExists');
      expect(source).not.toContain('command_receipts receipt WHERE');
    }
  });

  it('keeps every retired guard arm byte-identical in the native registry', async () => {
    const registry = await read('native_operations_read_sql.rs');
    for (const arm of retiredArms) expect(registry).toContain(arm);
    expect(registry).toContain('pub const RD_WORK_OPERATIONS_PACKAGE_OBLIGATIONS: &str');
    expect(registry).toContain('READ_WORK_OPERATIONS_PACKAGE_OBLIGATIONS,');
    const caller = await read('work-package-obligations.ts');
    expect(caller).toContain('operations_rd_work_operations_package_obligations');
    expect(caller).not.toContain('operationsReceiptVersionExists');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 43 to 42', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(43);
  });
});

describe('operations r10 owner-local exception candidate native cut', () => {
  const ENV = 'ERPX_NATIVE_OPERATIONS_LANE28_CONFIG';
  const config = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:3999', timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }],
  });
  const row = {
    id: 'ex:1', company_id: 'company', branch_id: 'branch', department_id: 'department',
    area: 'ops', source_kind: 'staff_task', source_id: 'task:1', source_version: 1,
    source_reference_json: '{}', policy_id: 'policy:1', policy_snapshot_json: '{}',
    title: 'Queue', issue: 'Issue', priority: 'normal', status: 'open', owner_id: 'owner',
    escalation_owner_id: null, resolution: null, created_by: 'owner', resolved_by: null,
    reviewed_by: null, version: 1, created_at: 1, updated_at: 2, due_at: 3,
  };

  it('keeps the retired statement only in the sqlx owner and removes the TS prepare', async () => {
    const [rust, caller] = await Promise.all([
      read('native_lane_28/exception_candidates.rs'),
      read('operations-exceptions.ts'),
    ]);
    expect(rust).toContain('pub const EXCEPTION_CANDIDATES_SQL');
    expect(rust).toContain('sqlx::query(EXCEPTION_CANDIDATES_SQL)');
    expect(rust).toContain("source_kind<>'field_service_order'");
    expect(caller).toContain('nativeLane28ExceptionCandidates(');
    expect(caller).not.toContain('.prepare(');
    // TS splicer file is deleted outright; Rust kinds own the statements.
    await expect(read('operations-alias-select-all.ts')).rejects.toThrow();
  });

  it('pins the retained routine head in the Rust owner', async () => {
    const rust = await readFile(new URL('../../../modules/operations/server/src/adapters/native_routines_read/postgres.rs', import.meta.url), 'utf8');
    expect(rust).toContain('SELECT t.* FROM routine_templates t WHERE t.company_id=$1');
    await expect(read('operations-alias-select-all.ts')).rejects.toThrow();
  });

  it('sends only bounded scope to the mounted native sqlx route', async () => {
    const previous = process.env[ENV];
    process.env[ENV] = config;
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ data: { candidates: [row] } }), {
        status: 200, headers: { 'content-type': 'application/json' },
      }),
    );
    try {
      const rows = await nativeLane28ExceptionCandidates('company', 'branch', 'department');
      expect(rows).toEqual([row]);
      const call = fetchMock.mock.calls[0]!;
      expect(String(call[0])).toContain('/operations/lane28/exception-candidates');
      const headers = new Headers(call[1]!.headers);
      expect(headers.get('x-erpx-context-company')).toBe('company');
      expect(headers.get('x-erpx-context-branch')).toBe('branch');
      expect(headers.get('x-erpx-context-department')).toBe('department');
      expect(call[1]!.body).toBeUndefined();
    } finally {
      fetchMock.mockRestore();
      if (previous === undefined) delete process.env[ENV];
      else process.env[ENV] = previous;
    }
  });

  it('resolves a second company registered under the same Holding without an actor', async () => {
    const previous = process.env[ENV];
    process.env[ENV] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3999', timeoutMs: 1000,
      holdings: [
        { origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' },
        { origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-2' },
      ],
    });
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ data: { candidates: [row] } }), {
        status: 200, headers: { 'content-type': 'application/json' },
      }),
    );
    try {
      await expect(nativeLane28ExceptionCandidates('company-2', null, null)).resolves.toEqual([row]);
      expect(new Headers(fetchMock.mock.calls[0]![1]!.headers).get('x-erpx-context-company')).toBe('company-2');
    } finally {
      fetchMock.mockRestore();
      if (previous === undefined) delete process.env[ENV];
      else process.env[ENV] = previous;
    }
  });

  it('fails closed on a malformed payload and without configuration', async () => {
    const previous = process.env[ENV];
    process.env[ENV] = config;
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ data: { candidates: [{ id: 'bad' }] } }), {
        status: 200, headers: { 'content-type': 'application/json' },
      }),
    );
    try {
      await expect(nativeLane28ExceptionCandidates('company', null, null))
        .rejects.toMatchObject({ code: 'OPERATIONS_LANE28_RESPONSE_INVALID' });
    } finally {
      fetchMock.mockRestore();
    }
    delete process.env[ENV];
    try {
      await expect(nativeLane28ExceptionCandidates('company', null, null))
        .rejects.toMatchObject({ status: 503, code: 'OPERATIONS_LANE28_CONFIGURATION_REQUIRED' });
    } finally {
      if (previous !== undefined) process.env[ENV] = previous;
    }
  });
});
