import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativeOperationsReadFirst,
} from '../../../modules/operations/server/src/adapters/native-operations-read';
import { OPERATIONS_EXISTS_HEAD } from '../../../modules/operations/server/src/adapters/read-tail-r55-sources';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Bare `SELECT 1 FROM` head successor, now owned by the Rust read registry. */
const retired = 'SELECT 1 FROM routine_templates t WHERE t.company_id=? AND t.project_id IS NOT NULL AND TRUE LIMIT 1';

describe('operations read-tail r56 bare select head is kind-fetch owned', () => {
  it('fetches the pinned kind and runs the Rust-planned head on the caller unit', async () => {
    const previous = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3999', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }],
    });
    const values = ['company-1'];
    try {
      const prepare = vi.fn(() => ({ bind: vi.fn() }));
      const batch = vi.fn(async () => [{ results: [{ allowed: 1 }], success: true, meta: { changes: 0, duration: 0 } }]);
      const db = { prepare, batch } as unknown as SqlDatabase;
      const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
        new Response(JSON.stringify({ data: { statements: [{ sql: retired, values }] } }), { status: 200, headers: { 'content-type': 'application/json' } }),
      );
      try {
        const row = await nativeOperationsReadFirst('operations_rd_metric_routine_project_probe_true', values, db);
        expect(row).toEqual({ allowed: 1 });
        const call = fetchMock.mock.calls[0]!;
        expect(String(call[0])).toContain('/operations/command-plan');
        expect(JSON.parse(String(call[1]!.body))).toMatchObject({ kind: 'operations_rd_metric_routine_project_probe_true', values });
        expect(prepare).toHaveBeenCalledWith(retired);
        expect(batch).toHaveBeenCalledTimes(1);
      } finally {
        fetchMock.mockRestore();
      }
    } finally {
      if (previous === undefined) delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
      else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previous;
    }
  });

  it('fails closed when the native read service is unavailable, with no TypeScript fallback', async () => {
    const previous = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    try {
      const db = { prepare: vi.fn(), batch: vi.fn() } as unknown as SqlDatabase;
      await expect(nativeOperationsReadFirst('operations_rd_metric_routine_project_probe_true', ['company-1'], db))
        .rejects.toMatchObject({ status: 503, code: 'OPERATIONS_NATIVE_READ_UNAVAILABLE' });
      expect(db.prepare).not.toHaveBeenCalled();
      expect(db.batch).not.toHaveBeenCalled();
    } finally {
      if (previous !== undefined) process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previous;
    }
  });

  it('retires the TS r56 helper, keeps the head in Rust and leaves r55 untouched', async () => {
    expect(existsSync(new URL('../../../modules/operations/server/src/adapters/read-tail-r56-sources.ts', import.meta.url))).toBe(false);
    const [native, rust] = await Promise.all([src('native-operations-read.ts'), src('native_operations_read_sql.rs')]);
    expect(native).not.toContain('OPERATIONS_SELECT_1_FROM');
    expect(native).not.toContain('OPERATIONS_RD_METRIC_ROUTINE_PROJECT_PROBE_TRUE');
    expect(rust).toContain('pub const RD_METRIC_ROUTINE_PROJECT_PROBE_TRUE');
    expect(rust).toContain(retired);
    expect(OPERATIONS_EXISTS_HEAD()).toBe('EXISTS(SELECT 1 FROM ');
  });

  it('retirement:ts-statements pins the operations SELECT KPI at 12', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(12);
    expect(total).toBeLessThan(89);
  });
});
