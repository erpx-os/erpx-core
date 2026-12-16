import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { audit } from '../../../scripts/testing/ts-sql-execution-audit';
import {
  isNativeOwnerWriteNoop,
  nativeAgentOwnerWriteNoopStatement,
} from '../../../modules/agent/server/src/adapters/native-owner-write';

const srcRoot = resolve(__dirname, '../../../modules/agent/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Agent read-tail r6 native retirement', () => {
  it('leaves no dynamic cross-owner projections (2 -> 0, misc12)', () => {
    const findings = audit().filter(finding => finding.path.startsWith('modules/agent/server/src/'));
    expect(findings.map(finding => `${finding.path}:${finding.kind}`)).toEqual([]);
  });

  it('plans the inert no-op through the native owner read byte for byte and fails closed', async () => {
    const calls: Array<{ sql: string; values: unknown[] }> = [];
    let prepared = '';
    const statement = {
      bind: (...values: unknown[]) => {
        calls.push({ sql: prepared, values });
        return statement as unknown as SqlStatement;
      },
      first: async () => null,
      all: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
      run: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
      raw: async () => [],
    } as unknown as SqlStatement;
    const db = {
      prepare(sql: string) {
        prepared = sql;
        return statement;
      },
    };

    const seen: Array<{ url?: string; body: string }> = [];
    let mode: 'ok' | 'bad-kind' = 'ok';
    const server = createServer((request, response) => {
      const chunks: Buffer[] = [];
      request.on('data', chunk => chunks.push(Buffer.from(chunk as Uint8Array)));
      request.on('end', () => {
        seen.push({ url: request.url, body: Buffer.concat(chunks).toString('utf8') });
        response.writeHead(200, { 'content-type': 'application/json' });
        response.end(JSON.stringify({
          data: {
            kind: mode === 'ok' ? 'ag_rd_owner_write_noop' : 'ag_rd_other',
            statements: [{ sql: 'SELECT 1', values: [] }],
          },
        }));
      });
    });
    await new Promise<void>(resolveListen => server.listen(0, '127.0.0.1', resolveListen));
    const previous = process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG;
    process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG = JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
      holdingSlug: 'acme',
      holdingId: 'h001',
      origin: 'https://acme.example.test',
      timeoutMs: 5000,
    });
    try {
      const noop = await nativeAgentOwnerWriteNoopStatement(db);
      expect(seen).toHaveLength(1);
      expect(seen[0]?.url).toBe('/api/v1/holdings/acme/agent/read-plan');
      expect(JSON.parse(seen[0]?.body ?? '{}')).toEqual({ kind: 'ag_rd_owner_write_noop', values: [] });
      expect(calls).toEqual([{ sql: 'SELECT 1', values: [] }]);
      expect(isNativeOwnerWriteNoop(noop)).toBe(true);

      mode = 'bad-kind';
      await expect(nativeAgentOwnerWriteNoopStatement(db)).rejects.toThrow();
      expect(calls).toHaveLength(1);

      const source = read('native-owner-write.ts');
      expect(source).not.toContain('nativeOwnerWriteNoopSql');
      expect(source).not.toContain('SELECT ');
      expect(source).toContain("const AG_RD_OWNER_WRITE_NOOP = 'ag_rd_owner_write_noop';");
    } finally {
      if (previous === undefined) delete process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG;
      else process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG = previous;
      await new Promise<void>(resolveClose => server.close(() => resolveClose()));
    }
  });

  it('keeps the Agent write transport free of direct SQL preparation', () => {
    const source = read('native-owner-write.ts');
    expect(source).toContain('nativeStatement(db, { sql: planned.sql, values: planned.values })');
    expect(source).toContain('const noop = await planOwnerWriteNoop(db, config);');
    expect(source.indexOf('planOwnerWriteNoop(db, config)')).toBeLessThan(source.indexOf("const suffix = options.control"));
    expect(source).not.toContain('db.prepare(');
    expect(source).not.toMatch(/\.prepare\(/);
    expect(source).not.toContain('SELECT ');
  });

  it('pins the retired residuals as owner-planned kinds (misc12)', () => {
    const gateway = read('ai-gateway.ts');
    const metric = read('executive-metric-projections.ts');
    expect(gateway).toContain("'ag_rd_gateway_reservation_facts'");
    expect(gateway).toContain('nativeAgentReadFirst');
    expect(gateway).not.toContain('scopeFence');
    expect(metric).toContain("'ag_rd_exec_metric_invocation_status'");
    expect(metric).toContain('nativeAgentReadPlan(kind, values)');
    expect(metric).toContain('executeNativeAll');
    expect(metric).not.toContain('sourceDb.prepare(sql)');
  });
});
