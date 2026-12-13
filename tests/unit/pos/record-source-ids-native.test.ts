import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
vi.mock('@erpx/commercial-server/public/purchase-command-boundary', () => ({
  posPackageEnforcementMode: async () =>
    process.env.ERPX_POS_PACKAGE_ENFORCEMENT === 'enforced' ? 'enforced' : 'disabled',
}));
import { readableRecordSourceIds } from '../../../modules/pos/server/src/adapters/records-source-facts';
import { posOwnerConfig, startNativeTransport, type NativeTransport } from '../../support/native-transport/server';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const saved = {
  config: process.env.ERPX_NATIVE_POS_OWNER_CONFIG,
  enforcement: process.env.ERPX_POS_PACKAGE_ENFORCEMENT,
  environment: process.env.ERPX_ENVIRONMENT,
};
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
});
afterEach(async () => {
  await server.close();
  for (const [key, value] of [
    ['ERPX_NATIVE_POS_OWNER_CONFIG', saved.config],
    ['ERPX_POS_PACKAGE_ENFORCEMENT', saved.enforcement],
    ['ERPX_ENVIRONMENT', saved.environment],
  ] as const) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
});

// Verbatim pre-switch rendered oracles from `records-source-facts.ts` at HEAD
// c7fe6ac (disabled and enforced modes probed). Byte-identity oracles only,
// never live query sources; the Rust registry carries these exact strings.
const PLAIN_SQL = `SELECT s.id FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pos.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))`;
const ENFORCED_SQL = `WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT s.id FROM pos_sales s CROSS JOIN purchase_clock WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=purchase_clock.observed_at AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=purchase_clock.observed_at
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pos.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))`;
const BINDINGS = ['company_1', 'branch_1', 'branch_1', null, null, 'asg_1', 'user_1', 'cashier'];

function actor(overrides: Record<string, unknown> = {}) {
  return {
    companyId: 'company_1', branchId: 'branch_1', departmentId: null,
    assignmentId: 'asg_1', userId: 'user_1', role: 'cashier',
    scope: { kind: 'branch' }, iam: { permissions: ['pos.read'] },
    ...overrides,
  } as never;
}

const cases = [
  { name: 'plain', mode: 'disabled', kind: 'pos_read_record_source_ids', sql: PLAIN_SQL },
  { name: 'enforced', mode: 'enforced', kind: 'pos_read_record_source_ids_enforced', sql: ENFORCED_SQL },
] as const;

describe('POS record-source ids native read', () => {
  it.each(cases)('requests the $name kind with byte parity and ordered binds', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    process.env.ERPX_POS_PACKAGE_ENFORCEMENT = item.mode;
    process.env.ERPX_ENVIRONMENT = 'local';
    server.enqueueJson({ data: { sql: item.sql, values: [...BINDINGS] } });
    const result = await readableRecordSourceIds(actor());
    expect(result).toEqual({ sql: item.sql, bindings: [...BINDINGS], denied: false });
    expect(server.requests).toHaveLength(1);
    const [request] = server.requests;
    expect(request!.url).toBe('/api/v1/companies/company_1/pos/owner-write');
    expect(request!.headers.host).toBe(new URL(server.baseUrl).host);
    expect(request!.method).toBe('POST');
    expect(request!.headers['x-erpx-context-company']).toBe('company_1');
    expect(request!.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(request!.json()).toEqual({ company: 'company_1', kind: item.kind, values: [...BINDINGS] });
    // Bind pin: placeholder count equals the positional value count exactly.
    expect(item.sql.match(/\?/g)?.length).toBe(BINDINGS.length);
    expect(BINDINGS.length).toBe(8);
  });

  it.each([
    { name: 'without pos.read', overrides: { iam: { permissions: [] } } },
    { name: 'with a department scope', overrides: { departmentId: 'dept_1' } },
  ])('keeps the WHERE FALSE sentinel with denied:true $name and never calls the native owner', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const result = await readableRecordSourceIds(actor(item.overrides));
    expect(result).toEqual({ sql: 'SELECT NULL::text id WHERE FALSE', bindings: [], denied: true });
    expect(server.requests).toHaveLength(0);
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    process.env.ERPX_POS_PACKAGE_ENFORCEMENT = 'disabled';
    await expect(readableRecordSourceIds(actor())).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('mounts both kinds in the Rust registries with byte-identical SQL', () => {
    const registry = read('read_tail_r34_reads.rs');
    const owner = read('owner_writes.rs');
    for (const item of cases) {
      expect(registry).toContain(`"${item.sql}"`);
      expect(registry).toContain(`"${item.kind}"`);
      expect(owner).toContain(`crate::adapters::read_tail_r34_reads::${item.kind === 'pos_read_record_source_ids' ? 'RECORD_SOURCE_IDS' : 'RECORD_SOURCE_IDS_ENFORCED'},`);
    }
    expect(registry).toContain('assert_eq!(KINDS.len(), 41)');
    expect(registry).toContain('assert_eq!(EXPECTED.len(), 35)');
    expect(owner).toContain('assert_eq!(KINDS.len(), 278)');
    expect(owner).toContain('assert_eq!(crate::adapters::read_tail_r34_reads::KINDS.len(), 41)');
    // Byte parity: the retired dynamic builders are gone from the TS port.
    const port = read('records-source-facts.ts');
    for (const retired of ['FROM pos_sales', 'assignmentReadSql', 'purchasedCapabilityPredicate', 'packageClockSql', 'pos_sales s'])
      expect(port).not.toContain(retired);
    expect(port).toContain('nativePosPlan');
    expect(port).toContain("'pos_read_record_source_ids_enforced' : 'pos_read_record_source_ids'");
  });

  it('retirement: TS SELECT tokens in POS server drop to 39', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(60);
  });
});
