import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import {
  LK_PORTAL_ACTIONS_SOURCE,
  nativeC360LockStatement,
  nativeC360ReadStatement,
} from '../../../modules/customer-360/server/src/adapters/native-customer-360-read';
import {
  LK_PORTAL_ACTIONS_SOURCE as SYNC_LK_PORTAL_ACTIONS_SOURCE,
  nativeC360SyncLock,
} from '../../../modules/customer-360/server/src/adapters/native-customer-360-lock';
import { customerPortalActionSourceReadLocks } from '../../../modules/customer-360/server/src/adapters/portal-source-locks';

const config = (overrides: Record<string, unknown> = {}) =>
  JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44997',
    timeoutMs: 1000,
    holdings: [
      { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' },
    ],
    ...overrides,
  });


const c360SrcRoot = resolve(__dirname, '../../../modules/customer-360/server/src');
const c360Src = (name: string) => readFileSync(resolve(c360SrcRoot, 'adapters', name), 'utf8');
const c360ReadOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};
describe('Customer 360 package-obligation native plan', () => {
  const key = 'ERPX_NATIVE_CUSTOMER_360_READ_CONFIG';
  const configured = () => config({
    privateBaseUrl: 'http://127.0.0.1:44998',
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
  });
  const withConfig = async (run: () => Promise<void>) => {
    const previous = process.env[key];
    process.env[key] = configured();
    try {
      await run();
    } finally {
      if (previous === undefined) delete process.env[key];
      else process.env[key] = previous;
    }
  };
  const reply = (sql: string, values: unknown[]) => async () =>
    new Response(JSON.stringify({ data: { statement: { sql, values } } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });

  it('plans the whole fact UNION with one Company bind and no TypeScript composition', async () => {
    await withConfig(async () => {
      const sql = "WITH scope AS(SELECT ?::text company_id)\n SELECT 'action' kind";
      const planned = await nativeC360ReadStatement('c360_rd_portal_package_obligations', ['company'], reply(sql, ['company']));
      expect(planned.sql).toBe(sql);
      expect(planned.values).toEqual(['company']);
      c360ReadOnly("SELECT 1 FROM (" + sql + ") facts");
      const obligations = c360Src('package-obligations.ts');
      expect(obligations).toContain("nativeC360ReadStatement('c360_rd_portal_package_obligations',[input.companyId])");
      expect(obligations).not.toContain('RD_PORTAL_PACKAGE_OBLIGATIONS');
      expect(obligations).toContain('executeNativeAll');
      expect(obligations).not.toContain('supportConclusionExists');
      expect(obligations).not.toContain('WITH scope AS${scope.sql}');
      expect(obligations).not.toContain('${actionHead.sql}');
      expect(obligations).not.toContain('${ackHead.sql}');
      expect(obligations).not.toContain('database.prepare');
      expect(obligations.match(/nativeC360ReadStatement\(/g) ?? []).toHaveLength(1);
      expect(obligations.match(/nativeC360LockStatement\(/g) ?? []).toHaveLength(1);
    });
  });

  it('plans the portal action source lock as a closed caller-unit lock kind', async () => {
    await withConfig(async () => {
      const sql = 'LOCK TABLE customer_portal_actions IN SHARE ROW EXCLUSIVE MODE';
      const planned = await nativeC360LockStatement(LK_PORTAL_ACTIONS_SOURCE, [], reply(sql, []));
      expect(planned.sql).toBe(sql);
      expect(planned.values).toEqual([]);
      await expect(nativeC360LockStatement('c360_rd_portal_package_obligations', [], reply(sql, []))).rejects.toThrow();
      await expect(nativeC360ReadStatement(LK_PORTAL_ACTIONS_SOURCE, [], reply(sql, []))).rejects.toThrow();
      await expect(nativeC360LockStatement(LK_PORTAL_ACTIONS_SOURCE, [], reply('SELECT 1', []))).rejects.toThrow();
      await expect(nativeC360LockStatement(LK_PORTAL_ACTIONS_SOURCE, [], reply('LOCK TABLE customer_portal_actions; DROP TABLE x', []))).rejects.toThrow();
      const obligations = c360Src('package-obligations.ts');
      expect(obligations).toContain('executeNativeRun(database,await nativeC360LockStatement(LK_PORTAL_ACTIONS_SOURCE,[]))');
      expect(obligations).not.toContain('LOCK TABLE customer_portal_actions');
    });
  });

  it('prepares the same lock synchronously for the synchronous source-lock caller', () => {
    const prepared: Array<{ sql: string; values: unknown[] }> = [];
    const database = {
      prepare(sql: string) {
        const row = { sql, values: [] as unknown[] };
        prepared.push(row);
        return {
          bind(...values: unknown[]) {
            row.values = values;
            return this;
          },
        };
      },
    } as never;
    expect(SYNC_LK_PORTAL_ACTIONS_SOURCE).toBe(LK_PORTAL_ACTIONS_SOURCE);
    const statements = customerPortalActionSourceReadLocks(database);
    expect(statements).toHaveLength(1);
    expect(prepared).toEqual([{
      sql: 'LOCK TABLE customer_portal_actions IN SHARE ROW EXCLUSIVE MODE',
      values: [],
    }]);
    expect(() => nativeC360SyncLock(database, 'c360_lk_unknown')).toThrow('CUSTOMER_360_LOCK_PLAN_INVALID');
    const locks = c360Src('portal-source-locks.ts');
    expect(locks).toContain('nativeC360SyncLock(database,LK_PORTAL_ACTIONS_SOURCE)');
    expect(locks).not.toContain('LOCK TABLE customer_portal_actions');
    const contract = JSON.parse(c360Src('customer-360-lock-plan-sources.json')) as Record<string, string>;
    expect(contract).toEqual({ [SYNC_LK_PORTAL_ACTIONS_SOURCE]: 'LOCK TABLE customer_portal_actions IN SHARE ROW EXCLUSIVE MODE' });
  });

  it('r3/r5-r9 families, locks, native reads and cross-owner pins stay independent', () => {
    const reads = c360Src('customer-read-sources.ts');
    expect(reads).not.toContain('const scopedRow ='); // retired: Rust-owned visibility kinds
    expect(reads).not.toContain('customerVisiblePredicate('); // retired: Rust-owned visibility kinds
    expect(reads).not.toContain('companyScopeSource'); // r18: native read plan
    // The TS timeline transport is deleted; Rust owns the events statements
    // and the retained bridge only registers their kinds and binds.
    expect(existsSync(resolve(c360SrcRoot, 'adapters/timeline.ts'))).toBe(false);
    expect(existsSync(resolve(c360SrcRoot, 'adapters/portal.ts'))).toBe(false);
    const bridge = c360Src('native-customer-360-read.ts');
    expect(bridge).not.toContain("export const RD_TIMELINE_EVENTS"); // retired export; Rust owns the kind family
    expect(bridge).toContain("import { timelinePurchasedSupport, timelineScope, timelineSupportVisible } from './customer-read-sources';");
    const rust = readFileSync(resolve(c360SrcRoot, 'adapters/native_360_read_sql.rs'), 'utf8');
    expect(rust).not.toContain('pub const RD_TIMELINE_EVENTS_32'); // family-2 retired
    expect(reads).not.toContain('scopedProjection'); // r13 head retired: timelineScope binds only
    expect(reads).toContain('export function timelineScope');
    const obligations = c360Src('package-obligations.ts');
    expect(obligations).toContain('assertPortalAuthorityPackageObligationSources');
    expect(obligations).toContain('nativeC360LockStatement(');
    expect(obligations).not.toContain('LOCK TABLE customer_portal_actions');
    expect(obligations).not.toContain('const supportConclusionExists=');
  });

  it('retirement r12: orphaned customer_portal_actions final-root projection is removed', () => {
    const ownerRoot = resolve(c360SrcRoot, '..');
    expect(existsSync(resolve(c360SrcRoot, 'adapters/final-root-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(c360SrcRoot, 'public/final-root-owner-projection-sources.ts'))).toBe(false);
    const pkg = JSON.parse(readFileSync(resolve(ownerRoot, 'package.json'), 'utf8')) as {
      exports: Record<string, unknown>;
    };
    expect(pkg.exports['./adapters/final-root-owner-projection-sources']).toBeUndefined();
    expect(pkg.exports['./public/final-root-owner-projection-sources']).toBeUndefined();
    // Native portal HTTP (`portal_http.rs`) owns the route; the unused TS
    // HTTP client bridge and its public re-export are retired.
    expect(existsSync(resolve(c360SrcRoot, 'adapters/native-customer-portal.ts'))).toBe(false);
    expect(existsSync(resolve(c360SrcRoot, 'public/native-customer-portal.ts'))).toBe(false);
    expect(pkg.exports['./adapters/native-customer-portal']).toBeUndefined();
    expect(pkg.exports['./public/native-customer-portal']).toBeUndefined();
    const removed = '@erpx/customer-360-server/public/final-root-owner-projection-sources';
    const removedAdapter = '@erpx/customer-360-server/adapters/final-root-owner-projection-sources';
    const removedPortal = '@erpx/customer-360-server/public/native-customer-portal';
    const removedPortalAdapter = '@erpx/customer-360-server/adapters/native-customer-portal';
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) files.push(path);
      }
    };
    walk(c360SrcRoot);
    walk(resolve(ownerRoot, '../../customer-authority/server/src'));
    for (const file of files) {
      const source = readFileSync(file, 'utf8');
      expect(source).not.toContain(removed);
      expect(source).not.toContain(removedAdapter);
      expect(source).not.toContain(removedPortal);
      expect(source).not.toContain(removedPortalAdapter);
    }
    const consumer = readFileSync(
      resolve(ownerRoot, '../../customer-authority/server/src/adapters/portal-access.ts'),
      'utf8',
    );
    expect(consumer).not.toContain('customer360ProjectionSources');
  });

  it('r15 native read plan: config is strict and unset fails closed', async () => {
    const key = 'ERPX_NATIVE_CUSTOMER_360_READ_CONFIG';
    const previous = process.env[key];
    const send = async () => new Response(JSON.stringify({
      data: { statement: { sql: 'SELECT 1', values: [] } },
    }), { status: 200, headers: { 'content-type': 'application/json' } });
    const plan = () => nativeC360ReadStatement('c360_rd_portal_package_obligations', ['company'], send);
    try {
      delete process.env[key];
      await expect(plan()).rejects.toThrow();
      process.env[key] = '{';
      await expect(plan()).rejects.toThrow();
      process.env[key] = JSON.stringify({
        privateBaseUrl: 'http://127.0.0.1:3100', timeoutMs: 1000,
        holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
      });
      await expect(plan()).rejects.toThrow(); // reserved port
      process.env[key] = JSON.stringify({
        privateBaseUrl: 'http://127.0.0.1:44998', timeoutMs: 1000,
        holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
        portalHoldingSlug: 'missing',
      });
      await expect(plan()).rejects.toThrow();
      process.env[key] = JSON.stringify({
        privateBaseUrl: 'http://127.0.0.1:44998', timeoutMs: 1000,
        holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
        portalHoldingSlug: 'acme',
      });
      await expect(plan()).resolves.toMatchObject({ sql: 'SELECT 1', values: [] });
    } finally {
      if (previous === undefined) delete process.env[key];
      else process.env[key] = previous;
    }
  });

  it('r15 native read plan: byte-pinned statements, strict admission and no TS fallback', async () => {
    const key = 'ERPX_NATIVE_CUSTOMER_360_READ_CONFIG';
    const previous = process.env[key];
    process.env[key] = config({
      privateBaseUrl: 'http://127.0.0.1:44998',
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
    });
    const send = (payload: unknown, status = 200) => async () =>
      new Response(JSON.stringify(payload), { status, headers: { 'content-type': 'application/json' } });
    try {
      const head = 'WITH scope AS(SELECT ?::text company_id)';
      const obligations = await nativeC360ReadStatement('c360_rd_portal_package_obligations', ['company'], send({ data: { statement: { sql: head + ' SELECT 1', values: ['company'] } } }));
      expect(obligations.sql).toBe(head + ' SELECT 1');
      expect(obligations.values).toEqual(['company']);
      // Family-2: portal-action kinds retired; the bridge rejects them
      // before any send (the native portal port executes those reads).
      await expect(nativeC360ReadStatement('c360_rd_portal_action_by_key', ['request-key'],
        send({ data: { statement: { sql: 'SELECT 1', values: ['request-key'] } } }))).rejects.toThrow();
      await expect(nativeC360ReadStatement('c360_rd_portal_action_by_binding', ['binding', 'acknowledge_delivery'],
        send({ data: { statement: { sql: 'SELECT 1', values: [] } } }))).rejects.toThrow();
      await expect(nativeC360ReadStatement('c360_rd_unknown', [], send({}))).rejects.toThrow();
      await expect(nativeC360ReadStatement('c360_rd_portal_package_obligations', ['company'],
        send({ data: { statement: { sql: 'INSERT INTO customer_portal_actions VALUES (?)', values: ['x'] } } }))).rejects.toThrow();
      await expect(nativeC360ReadStatement('c360_rd_portal_package_obligations', ['company'], send({}, 503))).rejects.toThrow();
      // The TS portal transport is deleted; the by-key statement executes in
      // the native portal port and no registry SQL remains for it.
      expect(existsSync(resolve(c360SrcRoot, 'adapters/portal.ts'))).toBe(false);
      const rustSql = readFileSync(resolve(c360SrcRoot, 'adapters/native_360_read_sql.rs'), 'utf8');
      expect(rustSql).not.toContain('const SQL_PORTAL_ACTION_BY_KEY'); // family-2 retired
      expect(rustSql).toContain('"c360_rd_portal_action_by_key"'); // tombstone pin
      expect(c360Src('native-customer-360-read.ts')).toContain('export function nativeC360ReadStatement(');
    } finally {
      if (previous === undefined) delete process.env[key];
      else process.env[key] = previous;
    }
  });

  it('retired fragment kinds are gone from the closed registry and TypeScript', () => {
    expect(existsSync(resolve(c360SrcRoot, 'adapters/obligation-fact-head.ts'))).toBe(false);
    const ts = c360Src('native-customer-360-read.ts');
    const rust = readFileSync(resolve(c360SrcRoot, 'adapters/native_360_read_sql.rs'), 'utf8');
    for (const gone of [
      'c360_rd_obligation_audit_exists',
      'c360_rd_obligation_action_head',
      'c360_rd_obligation_ack_head',
      'c360_rd_company_scope',
    ]) {
      const exact = new RegExp(`\\b${gone}\\b`);
      expect(ts).not.toMatch(exact);
      expect(rust).not.toMatch(exact);
    }
    expect(c360Src('native-customer-360-lock.ts')).toContain('export const LK_PORTAL_ACTIONS_SOURCE = "c360_lk_portal_actions_source";');
    expect(ts).toContain("export { LK_PORTAL_ACTIONS_SOURCE } from './native-customer-360-lock';");
    expect(ts).not.toContain("export const RD_PORTAL_PACKAGE_OBLIGATIONS");
    expect(ts).toContain("const RD_PORTAL_PACKAGE_OBLIGATIONS = 'c360_rd_portal_package_obligations';");
  });

  it('r18 retired: company-scope release kind is Rust-owned and no longer admitted by TS', async () => {
    const key = 'ERPX_NATIVE_CUSTOMER_360_READ_CONFIG';
    const previous = process.env[key];
    process.env[key] = config({
      privateBaseUrl: 'http://127.0.0.1:44998',
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
    });
    try {
      const send = async () => new Response(JSON.stringify({
        data: { statement: { sql: '(SELECT ?::text company_id) portal_release', values: [] } },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
      await expect(nativeC360ReadStatement('c360_rd_company_scope_portal_release', [], send)).rejects.toThrow();
      expect(c360Src('native-customer-360-read.ts')).not.toContain('c360_rd_company_scope_portal_release');
      // Retired fragment kind: no Rust registration remains; the scope text
      // survives only inside the portal-release statements that replaced it.
      const rustSql = c360Src('native_360_read_sql.rs');
      expect(rustSql).not.toContain('pub const RD_COMPANY_SCOPE_PORTAL_RELEASE');
      expect(rustSql).not.toContain('const SQL_COMPANY_SCOPE_PORTAL_RELEASE');
      const reads = c360Src('customer-read-sources.ts');
      expect(reads).not.toContain('companyScopeSource');
      expect(c360Src('package-obligations.ts')).not.toContain('WITH scope AS${scope.sql}');
      expect(existsSync(resolve(c360SrcRoot, 'adapters/portal.ts'))).toBe(false);
      // Family-4: the ENG probe planner is deleted from the Rust registry too.
      expect(c360Src('native_360_read_sql.rs')).not.toContain('pub const RD_PORTAL_RELEASE_ENG');
    } finally {
      if (previous === undefined) delete process.env[key];
      else process.env[key] = previous;
    }
  });

  it('retired portal-release kinds are no longer admitted by the TS bridge', async () => {
    const key = 'ERPX_NATIVE_CUSTOMER_360_READ_CONFIG';
    const previous = process.env[key];
    process.env[key] = config({
      privateBaseUrl: 'http://127.0.0.1:44998',
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
    });
    try {
      const send = async () => new Response(JSON.stringify({
        data: { statement: { sql: 'x', values: [] } },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
      for (const kind of ['c360_rd_portal_release_true', 'c360_rd_portal_release_false', 'c360_rd_portal_release_eng'])
        await expect(nativeC360ReadStatement(kind, ['company'], send)).rejects.toThrow();
      const bridge = c360Src('native-customer-360-read.ts');
      for (const gone of ['RD_PORTAL_RELEASE_TRUE', 'RD_PORTAL_RELEASE_FALSE', 'RD_PORTAL_RELEASE_ENG', 'c360_rd_portal_release_true', 'c360_rd_portal_release_false', 'c360_rd_portal_release_eng'])
        expect(bridge).not.toContain(gone);
      // The Rust gate owner executes the release decision natively
      // (customer-authority portal_binding owns its own release kind).
      // Family-3: the c360 TRUE/FALSE probe kinds are deleted from the
      // Rust registry. Family-4: the ENG dynamic planner is deleted too
      // (zero callers; TS bridge has excluded it since family-1).
      const rust = c360Src('native_360_read_sql.rs');
      expect(rust).not.toContain('pub const RD_PORTAL_RELEASE_TRUE');
      expect(rust).not.toContain('pub const RD_PORTAL_RELEASE_FALSE');
      expect(rust).not.toContain('const SQL_PORTAL_RELEASE_TRUE');
      expect(rust).not.toContain('const SQL_PORTAL_RELEASE_FALSE');
      expect(rust).not.toContain('pub const RD_PORTAL_RELEASE_ENG');
      expect(rust).not.toContain('plan_portal_release_eng');
    } finally {
      if (previous === undefined) delete process.env[key];
      else process.env[key] = previous;
    }
  });

  it('retirement r19:ts-statements is strictly lower than BEFORE=7 (expected 0)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(c360SrcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(7);
  });
});
