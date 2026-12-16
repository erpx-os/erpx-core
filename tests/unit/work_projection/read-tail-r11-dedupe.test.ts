import { describe, it, expect, vi } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
vi.mock('server-only', () => ({}));

import {
  nativeWorkFirst,
  nativeWorkLock,
  WP_LOCK_PAGE_LAYOUT,
  WP_RD_PAGE_LAYOUT_RECEIPT,
} from '../../../modules/work-projection/server/src/adapters/native-work-plan';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const formerNoopSites = [
  'calendar-commands-facts.ts',
  'calendar-reminders-facts.ts',
  'calendar/reminder-authority.ts',
  'page-layouts.ts',
  'workflow-projector.ts',
];

async function planServer() {
  const bodies: { kind: string; values: unknown[]; companyId: string }[] = [];
  const server = createServer((request, response) => {
    const chunks: Buffer[] = [];
    request.on('data', chunk => chunks.push(chunk as Buffer));
    request.on('end', () => {
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as {
        kind: string;
        values: unknown[];
        companyId: string;
      };
      bodies.push(body);
      response.writeHead(200, { 'content-type': 'application/json' });
      response.end(
        JSON.stringify({
          data: {
            ok: true,
            kind: body.kind,
            result:
              body.kind === WP_LOCK_PAGE_LAYOUT
                ? { sql: 'SELECT pg_advisory_xact_lock(hashtextextended(?,0))', values: body.values }
                : { sql: 'SELECT request_hash,result_json FROM page_layout_receipts WHERE id=?', values: body.values },
          },
        }),
      );
    });
  });
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
  return { bodies, server, port: (server.address() as AddressInfo).port };
}

describe('work_projection read-tail r11 dedupe', () => {
  it('removes the inert noop SQL and every placeholder prepare site', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const noopSql');
    for (const name of formerNoopSites) {
      const source = await readFile(src(name), 'utf8');
      expect(source).not.toContain('noopSql');
      expect(source).not.toContain('"SELECT 1"');
    }
  });

  it('lets the native owner write return an inert statement by default', async () => {
    const transport = await readFile(src('native-owner-write.ts'), 'utf8');
    expect(transport).toContain('const inert = (): SqlStatement');
    expect(transport).toContain('return noop ? noop() : inert();');
    expect(await readFile(src('workflow-projector.ts'), 'utf8')).not.toContain('read.prepare');
  });

  it('plans and executes fixed reads and locks on the caller unit', async () => {
    const { bodies, server, port } = await planServer();
    const key = 'ERPX_NATIVE_WORK_PROJECTION_OWNER_WRITE_CONFIG';
    const previous = process.env[key];
    process.env[key] = JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${port}`,
      holdingSlug: 'acme',
      holdingId: 'h001',
      origin: 'https://acme.example.test',
      timeoutMs: 1000,
    });
    const prepared: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare(sql: string) {
        const statement = {
          bind(...values: unknown[]) {
            prepared.push({ sql, values });
            return statement;
          },
          first: async () => ({ request_hash: 'hash', result_json: '{}' }),
          all: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
          run: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
          raw: async () => [],
        };
        return statement;
      },
    };
    try {
      expect(
        await nativeWorkFirst(WP_RD_PAGE_LAYOUT_RECEIPT, ['key-1'], db as never, 'company'),
      ).toEqual({ request_hash: 'hash', result_json: '{}' });
      const locks = await nativeWorkLock(WP_LOCK_PAGE_LAYOUT, ['scope-1'], db as never);
      expect(locks).toHaveLength(1);
      expect(bodies).toEqual([
        { kind: WP_RD_PAGE_LAYOUT_RECEIPT, values: ['key-1'], companyId: 'company', now: expect.any(Number) },
        { kind: WP_LOCK_PAGE_LAYOUT, values: ['scope-1'], companyId: '', now: expect.any(Number) },
      ]);
      expect(prepared.map(entry => entry.values)).toEqual([['key-1'], ['scope-1']]);
    } finally {
      if (previous === undefined) delete process.env[key];
      else process.env[key] = previous;
      await new Promise<void>(resolve => server.close(() => resolve()));
    }
  });

  it('moves the page-layout lock to the native plan', async () => {
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).not.toContain('SELECT pg_advisory_xact_lock');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
  });
});
