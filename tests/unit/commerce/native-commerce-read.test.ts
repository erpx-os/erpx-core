import { createHash } from 'node:crypto';
import { createServer, type Server } from 'node:http';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import {
  nativeCommerceGuard,
  nativeCommerceReadAll,
  nativeCommerceReadFirst,
  NativeCommerceReadError,
} from '../../../modules/commerce/server/src/adapters/native-commerce-read';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { readFile } from 'node:fs/promises';
import { existsSync, readFileSync } from 'node:fs';
import {
  COMMERCE_LOCK_ORDERS_WRITER,
  COMMERCE_LOCK_OWNER_SOURCES,
  COMMERCE_LOCK_RETURN_UPDATE,
  COMMERCE_LOCK_SERVICE_REFUND_SOURCES,
  COMMERCE_LOCK_STOCK_PRODUCT_UPDATE,
  nativeCommerceLock,
  nativeCommerceLockContract,
} from '../../../modules/commerce/server/src/adapters/native-commerce-lock';
import { ecommerceCommerceSettlementSourcesAsync } from '../../../modules/commerce/server/src/adapters/ecommerce-package-sources';
import { salesCommerceSettlementSourcesAsync } from '../../../modules/commerce/server/src/adapters/sales-package-sources';
import { inventoryExecutiveOwnerProjectionsAsync } from '../../../modules/commerce/server/src/adapters/inventory-executive-owner-projections';
// Family-22 successor: closed projection texts are owned by the native
// `commerce_rd_dedupe_*` kinds; the route-mock expectations below carry the
// exact literals as test-local oracles.
import { commercialOwnerProjectionSources } from '@erpx/inventory-server/public/commercial-owner-projection-sources';
import { commercialOwnerProjectionSources as financeProjectionSources } from '@erpx/finance-server/public/commercial-owner-projection-sources';

const host = 'acme.example.com';
const origin = `https://${host}`;
const company = 'company';

const config = (privateBaseUrl: string) =>
  JSON.stringify({ privateBaseUrl, host, holdingSlug: 'acme', origin, timeoutMs: 1000 });

let server: Server | undefined;
afterEach(() => {
  server?.close();
  server = undefined;
  delete process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
});

async function listen(
  handler: (req: { headers: Record<string, unknown>; url?: string; body: string }) => {
    status: number;
    value: unknown;
  },
): Promise<string> {
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const result = handler({
        headers: req.headers,
        url: req.url,
        body: Buffer.concat(chunks).toString('utf8'),
      });
      res.writeHead(result.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result.value));
    });
  });
  await new Promise<void>(resolve => server!.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return `http://127.0.0.1:${address.port}`;
}

type Call = { sql: string; values: unknown[]; first: boolean };
/** Minimal caller unit: records the owner-planned statement it is asked to run. */
function database(calls: Call[], row: unknown = { one: 1 }): SqlDatabase {
  const db: Record<string, unknown> = {
    prepare(sql: string) {
      const call: Call = { sql, values: [], first: false };
      calls.push(call);
      return {
        bind(...values: unknown[]) {
          call.values = values;
          return this;
        },
        async first<T>() {
          call.first = true;
          return row as T;
        },
        async all<T>() {
          return { results: [row] as T[] };
        },
        async run<T>() {
          return { results: [] as T[], success: true, meta: { changes: 1, duration: 0 } };
        },
      };
    },
  };
  return db as unknown as SqlDatabase;
}

describe('native Commerce read transport', () => {
  it('fails closed when the native owner transport is not configured', async () => {
    delete process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
    await expect(
      nativeCommerceReadFirst('commerce_rd_pms_warehouse_active', [company], database([])),
    ).rejects.toMatchObject({ code: 'COMMERCE_READ_UNAVAILABLE', status: 503 });
  });

  it('fails closed on a malformed native owner transport configuration', async () => {
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config('http://127.0.0.1:3100');
    await expect(
      nativeCommerceReadFirst('commerce_rd_pms_settings_exists', [company], database([])),
    ).rejects.toBeInstanceOf(NativeCommerceReadError);
  });

  it('sends only kind and values, then returns the natively executed first row', async () => {
    let request: { headers: Record<string, unknown>; url?: string; body: string } | undefined;
    const row = { one: 1 };
    const base = await listen(req => {
      request = req;
      return { status: 200, value: { data: { results: [row] } } };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    const calls: Call[] = [];
    await expect(
      nativeCommerceReadFirst('commerce_rd_pms_warehouse_active', [company], database(calls, row)),
    ).resolves.toEqual(row);
    // The wire carries no SQL from the TS side.
    expect(JSON.parse(request!.body)).toEqual({
      kind: 'commerce_rd_pms_warehouse_active',
      values: [company],
    });
    expect(request!.headers).toMatchObject({
      host,
      origin,
      accept: 'application/json',
      'content-type': 'application/json',
    });
    expect(request!.url).toBe('/api/v1/holdings/acme/commerce/read-execute');
    // Execution happens in Rust; the retained caller unit is never prepared on.
    expect(calls).toEqual([]);
  });

  it('supports all-row reads executed natively', async () => {
    const base = await listen(() => ({
      status: 200,
      value: { data: { results: [{ one: 1 }] } },
    }));
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    const calls: Call[] = [];
    await expect(
      nativeCommerceReadAll('commerce_rd_pms_settings_exists', [company], database(calls)),
    ).resolves.toEqual([{ one: 1 }]);
    expect(calls).toEqual([]);
  });

  it('sends the validated actor session headers on a complete actor read', async () => {
    let request: { headers: Record<string, unknown>; url?: string; body: string } | undefined;
    const base = await listen(req => {
      request = req;
      return { status: 200, value: { data: { results: [{ one: 1 }] } } };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    await expect(
      nativeCommerceReadFirst('commerce_rd_attachment_witness_order', ['order-1'], database([]), {
        userId: 'user-1',
        companyId: 'company-actor',
        assignmentId: 'assignment-1',
      }),
    ).resolves.toEqual({ one: 1 });
    expect(request!.headers).toMatchObject({
      'x-erpx-context-user': 'user-1',
      'x-erpx-context-company': 'company-actor',
      'x-erpx-context-assignment': 'assignment-1',
    });
  });

  it('rejects a supplied actor without a company instead of using the default holding company', async () => {
    let hits = 0;
    const base = await listen(() => {
      hits += 1;
      return { status: 200, value: { data: { results: [{ one: 1 }] } } };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = JSON.stringify({
      privateBaseUrl: base,
      timeoutMs: 1000,
      holdings: [{ host, holdingSlug: 'acme', origin, companyId: 'acme-co' }],
    });
    await expect(
      nativeCommerceReadFirst('commerce_rd_attachment_witness_order', ['order-1'], database([]), {
        userId: 'user-1',
        assignmentId: 'assignment-1',
      }),
    ).rejects.toMatchObject({ code: 'COMMERCE_READ_SESSION_REQUIRED', status: 401 });
    expect(hits).toBe(0);
  });

  it('rejects partial actors without a request', async () => {
    let hits = 0;
    const base = await listen(() => {
      hits += 1;
      return { status: 200, value: { data: { results: [{ one: 1 }] } } };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    await expect(
      nativeCommerceReadFirst('commerce_rd_attachment_witness_order', ['order-1'], database([]), {
        userId: 'user-1',
        companyId: 'company-actor',
      }),
    ).rejects.toMatchObject({ code: 'COMMERCE_READ_SESSION_REQUIRED', status: 401 });
    await expect(
      nativeCommerceReadFirst('commerce_rd_attachment_witness_order', ['order-1'], database([]), {
        userId: '',
        companyId: 'company-actor',
        assignmentId: 'assignment-1',
      }),
    ).rejects.toMatchObject({ code: 'COMMERCE_READ_SESSION_REQUIRED', status: 401 });
    expect(hits).toBe(0);
  });

  it('threads the WorkContext actor into the Files attachment witness read', () => {
    const text = readFileSync(
      new URL('../../../modules/commerce/server/src/adapters/attachment-purchases.ts', import.meta.url),
      'utf8',
    );
    expect(text).toContain('{userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}');
    expect(text).toContain('await witness(database,target,actor)');
  });

  it('threads the WorkContext actor through every Commerce attachment source image', () => {
    const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
    const commerceRead = read('../../../modules/commerce/server/src/adapters/attachment-read.ts');
    expect(commerceRead).toContain('commerceAttachmentReadSourceImage(database,actor,target,source.targetId)');
    expect(commerceRead).toContain('nativeCommerceReadFirst<Record<string,unknown>>(scopeKind,[actor.companyId,actor.branchId,actor.departmentId,...current.args],database,{userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId})');
    const procurementSources = read('../../../modules/commerce/server/src/adapters/procurement-attachment-sources.ts');
    expect(procurementSources).toContain('{actor:input.actor,warehouseIds:');
    expect(procurementSources).toContain("commerceAttachmentReadSourceImage(database,input.actor,'purchase_order',input.orderId)");
    expect(procurementSources).toContain("commerceAttachmentReadSourceImage(database,input.actor,'commerce_fulfillment',id)");
    const procurementReadSources = read('../../../modules/procurement/server/src/adapters/attachment-read-sources.ts');
    expect(procurementReadSources).toContain('procurementAttachmentCommerceSourceImage(database,{actor,warehouseId:source.warehouse_id');
    const inventoryReadSources = read('../../../modules/inventory/server/src/adapters/attachment-read-sources.ts');
    expect(inventoryReadSources).toContain('inventoryAttachmentCommerceSourceImage(database,{actor,warehouseIds:native.warehouse_ids');
    for (const [path, name] of [
      ['../../../modules/procurement/server/src/adapters/attachment-read.ts', 'procurementAttachmentReadSourceImage(database,actor,target,source.targetId)'],
      ['../../../modules/inventory/server/src/adapters/attachment-read.ts', 'inventoryAttachmentReadSourceImage(database,actor,target,source.targetId)'],
    ] as const) expect(read(path), name).toContain(name);
  });

  it('scopes the attachment witness reads to the actor company on the owning table', () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    const exec = readFileSync(adapters('native_commerce_read_exec.rs'), 'utf8');
    const purchases = readFileSync(adapters('attachment-purchases.ts'), 'utf8');
    const serviceFacts = readFileSync(adapters('attachments-service-facts.ts'), 'utf8');
    expect(plans).toContain("FROM commerce_orders commerce_file_target WHERE commerce_file_target.id=? AND commerce_file_target.company_id=?");
    expect(plans).toContain("FROM commerce_returns commerce_file_target WHERE commerce_file_target.id=? AND commerce_file_target.company_id=?");
    expect(plans).toContain("FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=? AND EXISTS(SELECT 1 FROM commerce_orders parent WHERE parent.id=commerce_file_target.order_id AND parent.company_id=?)");
    expect(plans).not.toContain('FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=?)::text witness');
    for (const kind of ['RD_ATTACHMENT_WITNESS_ORDER', 'RD_ATTACHMENT_WITNESS_FULFILLMENT', 'RD_ATTACHMENT_WITNESS_RETURN']) {
      expect(plans, kind).toContain(`kind: ${kind},`);
      expect(exec, kind).toContain(kind);
    }
    expect(exec).toContain('fn scoped_by_id_attachment_purchase_kinds_append_actor_company()');
    expect(purchases).toContain('[target.id]');
    expect(serviceFacts).toContain("'commerce_rd_guard_attachment_purchase_order_version'");
    expect(serviceFacts).toContain('[targetId,companyId,version]');
    expect(plans).toContain("EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND kind='purchase')");
    expect(exec).toContain('"PERMISSION_REQUIRED"');
    expect(exec).toContain('actor.validate()?');
  });

  it('returns null when the natively executed read yields no rows', async () => {
    const base = await listen(() => ({ status: 200, value: { data: { results: [] } } }));
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    await expect(
      nativeCommerceReadFirst('commerce_rd_pms_settings_exists', [company], database([])),
    ).resolves.toBeNull();
  });

  it('fails closed on a malformed native read reply', async () => {
    const base = await listen(() => ({ status: 200, value: { data: { statements: [] } } }));
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    await expect(
      nativeCommerceReadFirst('commerce_rd_pms_settings_exists', [company], database([])),
    ).rejects.toMatchObject({ code: 'COMMERCE_READ_RESPONSE_INVALID', status: 503 });
  });

  it('plans a caller-unit guard and runs it through the workflow assertion writer', async () => {
    const guardSql = "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND version=? AND status='active')";
    let workflowRequest: { headers: Record<string, unknown>; url?: string; body: string } | undefined;
    const base = await listen(req => {
      if (req.url?.endsWith('/commerce/command-plan'))
        return { status: 200, value: { data: { statements: [{ sql: guardSql, values: ['product', 3] }] } } };
      if (req.url?.includes('/workflow/wave3-command')) {
        workflowRequest = req;
        return { status: 200, value: { data: { sql: 'SELECT 1', values: [] } } };
      }
      return { status: 404, value: {} };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({
      privateBaseUrl: base,
      timeoutMs: 1000,
      systemHoldingId: 'acme',
    });
    const calls: Call[] = [];
    const db = database(calls);
    const guard = nativeCommerceGuard(
      db,
      'command',
      'guard',
      'commerce_rd_guard_product_active_version',
      ['product', 3],
    ) as unknown as { withContext(context: { companyId: string; userId: string; assignmentId: string; db: SqlDatabase; now: number }): { run(): Promise<unknown> } };
    await guard.withContext({ companyId: company, userId: 'user-1', assignmentId: 'assignment-1', db, now: 1 }).run();
    expect(workflowRequest!.headers).toMatchObject({
      'x-erpx-context-company': company,
      'x-erpx-context-user': 'user-1',
      'x-erpx-context-assignment': 'assignment-1',
    });
    expect(calls).toEqual([{ sql: 'SELECT 1', values: [], first: false }]);
    delete process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
  });
});

const adapters = (file: string) =>
  new URL(`../../../modules/commerce/server/src/adapters/${file}`, import.meta.url);

const readTailCases = [] as const;

/** Retired TS warehouse/product guard text; the mounted native kinds own the
 * exact literals now (wire const, statement, kind registration, bind count
 * and TS bridge export all pinned against the Rust registry). */
const nativeTailCases = [
  {
    name: 'COMMERCE_WAREHOUSE_ACTIVE_SQL',
    rd: 'RD_WAREHOUSE_ACTIVE',
    wire: 'commerce_rd_warehouse_active',
    binds: 4,
    literal: "SELECT * FROM commerce_warehouses WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?)",
    files: [],
    native: [
      'commerce.ts',
      'ecommerce-sources.ts',
      'initial-physical-stock-count-sources.ts',
      'inventory-counts-sources.ts',
      'production-command-sources.ts',
    ],
  },
  {
    name: 'COMMERCE_ACTIVE_WAREHOUSES_SQL',
    rd: 'RD_WAREHOUSES_ACTIVE',
    wire: 'commerce_rd_warehouses_active',
    binds: 3,
    literal: "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name",
    files: [],
    native: ['ecommerce-sources.ts', 'inventory-counts-sources.ts', 'production-command-sources.ts'],
  },
  {
    name: 'COMMERCE_WAREHOUSE_BRANCH_ACTIVE_SQL',
    rd: 'RD_WAREHOUSE_BRANCH_ACTIVE',
    wire: 'commerce_rd_warehouse_branch_active',
    binds: 2,
    literal: "SELECT id,name FROM commerce_warehouses WHERE company_id=? AND branch_id=? AND status='active'",
    files: [],
    native: ['pms-command-facts.ts', 'pms-hospitality-setup-facts.ts'],
  },
  {
    name: 'COMMERCE_PRODUCT_ACTIVE_SQL',
    rd: 'RD_PRODUCT_ACTIVE',
    wire: 'commerce_rd_product_active',
    binds: 2,
    literal: "SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active'",
    files: [],
    native: ['commerce.ts', 'inventory-counts-sources.ts'],
  },
] as const;

describe('commerce read-tail r11 warehouse/product guard dedupe', () => {
  it('keeps exactly one byte-identical literal per shared constant', async () => {
    const shared = await readFile(adapters('guarded-source-dedupe-sql.ts'), 'utf8');
    // The warehouse-identity TS const is retired; its exact literal is
    // owned by the mounted native kinds. Family-22: the shared TS file is
    // a comment-only stub; the returns point renderer's production output
    // is owned by `commerce_rd_dedupe_returns_pending_refund_count`.
    expect(shared.split('SELECT id,company_id,branch_id,status FROM commerce_warehouses').length - 1).toBe(0);
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('"SELECT id,company_id,branch_id,status FROM commerce_warehouses"');
    const bridge = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    for (const { name, rd, wire, binds, literal } of nativeTailCases) {
      expect(plans, name).toContain(`pub const ${rd}: &str = "${wire}";`);
      expect(plans, name).toContain(`"${literal}"`);
      expect(plans, name).toContain(`kind: ${rd},`);
      expect(plans, name).toContain(`${binds}usize`);
      // Lane462 round-2 cutover: RD_PRODUCT_ACTIVE bridge const retired; its
      // callers (commerce.ts, inventory-counts-sources.ts) carry the literal.
      // Lane488 P1 cutover round7: RD_WAREHOUSES_ACTIVE bridge const retired;
      // its caller (ecommerce-sources.ts) carries the literal.
      // Lane502 P1 cutover round9: RD_WAREHOUSE_BRANCH_ACTIVE bridge const
      // retired; its caller (pms-hospitality-setup-facts.ts) carries the literal.
      // Lane731 P1 cutover: RD_WAREHOUSE_ACTIVE bridge const retired; its
      // remaining callers carry the exact wire literal.
      if (rd === 'RD_PRODUCT_ACTIVE' || rd === 'RD_WAREHOUSES_ACTIVE' || rd === 'RD_WAREHOUSE_BRANCH_ACTIVE' || rd === 'RD_WAREHOUSE_ACTIVE') expect(bridge, name).not.toContain(`export const ${rd} = '${wire}';`);
      else expect(bridge, name).toContain(`export const ${rd} = '${wire}';`);
      expect(shared, name).not.toContain(literal);
    }
    expect(shared.split('SELECT').length - 1).toBe(0);
    expect(shared).toContain('commerce_rd_dedupe_returns_pending_refund_count');
  });

  it('backs every call site with its shared constant or a native read kind', async () => {
    for (const { name, literal, files, native } of [...readTailCases, ...nativeTailCases]) {
      for (const file of files) {
        const text = await readFile(adapters(file), 'utf8');
        expect(text.split(literal).length - 1, `${name} inline in ${file}`).toBe(0);
        expect(text, `${name} import in ${file}`).toContain(name);
      }
      for (const file of native) {
        const text = await readFile(adapters(file), 'utf8');
        expect(text.split(literal).length - 1, `${name} inline in ${file}`).toBe(0);
        expect(text, `${name} import removed from ${file}`).not.toContain(name);
        expect(text, `${name} native delegation in ${file}`).toContain('nativeCommerceRead');
      }
    }
  });

  it('shares billing, master, receipt, branch-label and stock-lock text', async () => {
    // Billing-test source key, both master sources and the branch label are
    // owned byte-for-byte by mounted native kinds (the branch label fragment
    // is expanded inside the exec-metric branch kinds).
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    const bridge = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    expect(plans).toContain('pub const RD_BILLING_TEST_SOURCE_KEY: &str = "commerce_rd_billing_test_source_key";');
    expect(plans).toContain('"SELECT 1 FROM billing_test_finance_entries WHERE source_key=?"');
    expect(plans).toContain('kind: RD_BILLING_TEST_SOURCE_KEY,');
    // Lane488 P1 cutover round7: billing-test bridge consts retired; the
    // billing-test-finance call sites carry the exact wire literals.
    expect(bridge).not.toContain("export const RD_BILLING_TEST_SOURCE_KEY = 'commerce_rd_billing_test_source_key';");
    const billingSource = await readFile(adapters('billing-test-finance.ts'), 'utf8');
    for (const wire of ['commerce_rd_billing_test_entry', 'commerce_rd_billing_test_source_key', 'commerce_rd_billing_test_totals', 'commerce_rd_billing_test_balance']) expect(billingSource, wire).toContain(`'${wire}'`);
    for (const name of ['RD_BILLING_TEST_ENTRY', 'RD_BILLING_TEST_SOURCE_KEY', 'RD_BILLING_TEST_TOTALS', 'RD_BILLING_TEST_BALANCE']) expect(billingSource, name).not.toContain(name);
    expect(plans).toContain('pub const RD_MASTER_PRODUCT_SOURCE: &str = "commerce_rd_master_product_source";');
    expect(plans).toContain('SELECT to_jsonb(master)::text source FROM commerce_products master WHERE id=? AND company_id=?');
    expect(plans).toContain('kind: RD_MASTER_PRODUCT_SOURCE,');
    expect(plans).toContain('pub const RD_MASTER_WAREHOUSE_SOURCE: &str = "commerce_rd_master_warehouse_source";');
    expect(plans).toContain('SELECT to_jsonb(master)::text source FROM commerce_warehouses master WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)');
    expect(plans).toContain('kind: RD_MASTER_WAREHOUSE_SOURCE,');
    expect(bridge).not.toContain("export const RD_MASTER_WAREHOUSE_SOURCE = 'commerce_rd_master_warehouse_source';");
    expect(bridge).not.toContain("export const RD_MASTER_PRODUCT_SOURCE = 'commerce_rd_master_product_source';");
    // Lane497 P1 cutover round8: manufacturing-initial-physical-stock-masters
    // carries the exact wire literals for the master/receipt-image kinds.
    // Lane502 P1 cutover round9: pos-startup-masters carries the same wire
    // literals; the master bridge consts are retired.
    // Lane731 P1 cutover: RD_POSTING_RECEIPT bridge const retired; both
    // master callers carry its exact wire literal.
    const mfgMasterSource = await readFile(adapters('manufacturing-initial-physical-stock-masters.ts'), 'utf8');
    for (const wire of ['commerce_rd_master_product_source', 'commerce_rd_master_warehouse_source', 'commerce_rd_expense_receipt_image']) expect(mfgMasterSource, wire).toContain(`'${wire}'`);
    for (const name of ['RD_MASTER_PRODUCT_SOURCE', 'RD_MASTER_WAREHOUSE_SOURCE', 'RD_EXPENSE_RECEIPT_IMAGE']) expect(mfgMasterSource, name).not.toContain(name);
    expect(mfgMasterSource).toContain("'commerce_rd_posting_receipt'");
    expect(mfgMasterSource).not.toContain('RD_POSTING_RECEIPT');
    const posStartupSource = await readFile(adapters('pos-startup-masters.ts'), 'utf8');
    for (const wire of ['commerce_rd_master_product_source', 'commerce_rd_master_warehouse_source', 'commerce_rd_expense_receipt_image']) expect(posStartupSource, wire).toContain(`'${wire}'`);
    for (const name of ['RD_MASTER_PRODUCT_SOURCE', 'RD_MASTER_WAREHOUSE_SOURCE', 'RD_EXPENSE_RECEIPT_IMAGE']) expect(posStartupSource, name).not.toContain(name);
    expect(posStartupSource).toContain("'commerce_rd_posting_receipt'");
    expect(posStartupSource).not.toContain('RD_POSTING_RECEIPT');
    expect(plans).toContain('pub const RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH: &str =');
    expect(plans).toContain('"commerce_rd_exec_metric_sales_fulfillment_rate_branch"');
    expect(plans).toContain(`COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Company-wide')`);
    expect(plans).toContain('kind: RD_EXEC_METRIC_SALES_FULFILLMENT_RATE_BRANCH,');
    const lockPlans = JSON.parse(
      readFileSync(adapters('commerce-lock-plans.json'), 'utf8'),
    ) as Record<string, string>;
    expect(lockPlans.commerce_lock_stock_product_update).toContain('SELECT product_id FROM (');
    expect(lockPlans.commerce_lock_stock_product_update).toContain('FOR UPDATE');

    const files = [
      'billing-test-finance.ts',
      'manufacturing-initial-physical-stock-masters.ts',
      'pos-startup-masters.ts',
      'executive-metric-projections.ts',
      'pos-core-facts.ts',
      'inventory-consumption-sources.ts',
    ];
    for (const file of files) {
      const text = await readFile(adapters(file), 'utf8');
      expect(text.split('SELECT 1 FROM billing_test_finance_entries').length - 1, file).toBe(0);
      expect(text.split('to_jsonb(master)::text source').length - 1, file).toBe(0);
      expect(text.split('to_jsonb(receipt)::text source').length - 1, file).toBe(0);
      expect(text.split('COALESCE((SELECT n.display_name').length - 1, file).toBe(0);
      expect(text.split('SELECT product_id FROM (').length - 1, file).toBe(0);
    }
    // Lane497 P1 cutover round8: inventory-consumption bridge consts retired;
    // its call sites carry the exact wire literals.
    // Lane731 P1 cutover: RD_GUARD_STOCK_VERSION bridge const retired too.
    const inventorySource = await readFile(adapters('inventory-consumption-sources.ts'), 'utf8');
    for (const wire of ['commerce_rd_stock_available_rows', 'commerce_rd_stock_service_row', 'commerce_rd_guard_stock_available']) expect(inventorySource, wire).toContain(`'${wire}'`);
    for (const name of ['RD_STOCK_AVAILABLE_ROWS', 'RD_STOCK_SERVICE_ROW', 'RD_GUARD_STOCK_AVAILABLE']) expect(inventorySource, name).not.toContain(name);
    expect(inventorySource).toContain("'commerce_rd_guard_stock_version'");
    expect(inventorySource).not.toContain('RD_GUARD_STOCK_VERSION');
    for (const name of ['RD_STOCK_AVAILABLE_ROWS', 'RD_STOCK_SERVICE_ROW', 'RD_GUARD_STOCK_AVAILABLE', 'RD_PMS_PRODUCT_OPTIONS', 'RD_PMS_WAREHOUSE_ID', 'RD_PMS_PRODUCT_WAREHOUSE_SCOPE']) expect(bridge, name).not.toContain(`export const ${name} = `);
  });

  it('reuses the mounted five-bind native receipt image for both stock-master own-receipt reads', async () => {
    // Lane497 P1 cutover round8: the manufacturing caller carries the wire literal.
    // Lane502 P1 cutover round9: the pos-startup caller carries it too.
    // Lane506 P1 cutover round10: expense-posting-setup carries it too and
    // the bridge const is retired.
    const literalCall = "nativeCommerceReadFirst<{image:string}>('commerce_rd_expense_receipt_image',[key,operation,actor.userId,id,actor.companyId],database)";
    const shared = await readFile(adapters('guarded-source-dedupe-sql.ts'), 'utf8');
    expect(shared).not.toContain('COMMERCE_OWN_RECEIPT_SOURCE_SQL');
    expect(shared.split('to_jsonb(receipt)::text source').length - 1).toBe(0);
    for (const file of ['manufacturing-initial-physical-stock-masters.ts', 'pos-startup-masters.ts']) {
      const text = await readFile(adapters(file), 'utf8');
      expect(text.split(literalCall).length - 1, `${file} native call`).toBe(1);
      expect(text, `${file} native kind`).not.toContain('RD_EXPENSE_RECEIPT_IMAGE');
      expect(text, `${file} no TS SQL`).not.toContain('SELECT ');
      expect(text, `${file} no retired constant`).not.toContain('COMMERCE_OWN_RECEIPT_SOURCE_SQL');
      expect(text, `${file} no retired projection`).not.toContain('to_jsonb(receipt)::text source');
    }
  });

  it('reuses the posting mapping state in the three posting setups and drops the zero-importer adapter', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_POSTING_MAPPING_STATE: &str = "commerce_rd_posting_mapping_state";');
    expect(plans).toContain('kind: RD_POSTING_MAPPING_STATE,');
    expect(plans).toContain('chart_id \\"chartId\\"');
    expect(plans).toContain('cash_account_id \\"cashAccountId\\"');
    expect(plans).toContain('FROM commerce_settings WHERE company_id=?');
    // Lane560 P1 cutover FINAL: RD_POSTING_MAPPING_STATE bridge const retired;
    // every prod caller carries the exact wire literal.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain("export const RD_POSTING_MAPPING_STATE = 'commerce_rd_posting_mapping_state';");
    for (const file of [
      'sales-goods-posting-setup.ts',
      'pos-posting-setup.ts',
      'pos-posting-setup-sources.ts',
      'manufacturing-posting-setup-sources.ts',
    ]) {
      const text = await readFile(adapters(file), 'utf8');
      expect(text, file).toContain("'commerce_rd_posting_mapping_state'");
      expect(text, file).not.toContain('RD_POSTING_MAPPING_STATE');
      expect(text.split('COMMERCE_POSTING_MAPPING_STATE_SQL').length - 1, file).toBe(0);
      expect(text.split('SELECT ${fields.map(').length - 1, file).toBe(0);
    }
    // The TS manufacturing posting-setup adapter is retired (native
    // posting_setup.rs owns initialize); its mapping-state caller is
    // manufacturing-posting-setup-sources.ts, asserted in the loop above.
    expect(existsSync(adapters('manufacturing-posting-setup.ts'))).toBe(false);
    // Lane472 P1 cutover round4: posting-setup.ts carries the exact wire
    // literal now; Lane560 retired the bridge const for its last callers.
    expect(await readFile(adapters('posting-setup.ts'), 'utf8')).toContain("'commerce_rd_posting_mapping_state'");
    expect(await readFile(adapters('posting-setup.ts'), 'utf8')).not.toContain('RD_POSTING_MAPPING_STATE');
    await expect(readFile(adapters('finance-supplier-payment-source-facts.ts'), 'utf8')).rejects.toThrow();
  });

  it('retires the RD_MFG_INITIAL_STOCK_SOURCE bridge const; its sole caller carries the wire literal', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_MFG_INITIAL_STOCK_SOURCE: &str = "commerce_rd_mfg_initial_stock_source";');
    expect(plans).toContain('kind: RD_MFG_INITIAL_STOCK_SOURCE,');
    const bridge = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    expect(bridge).not.toContain("export const RD_MFG_INITIAL_STOCK_SOURCE = 'commerce_rd_mfg_initial_stock_source';");
    const source = await readFile(adapters('manufacturing-initial-physical-stock-sources.ts'), 'utf8');
    expect(source).toContain("'commerce_rd_mfg_initial_stock_source'");
    expect(source).not.toContain('RD_MFG_INITIAL_STOCK_SOURCE');
  });
});

describe('commerce r33 stock lock plan cutover', () => {
  const lockLiteral = 'SELECT warehouse_id FROM (';

  it('keeps one byte-identical FOR UPDATE plan in the owner JSON contract', async () => {
    const plans = JSON.parse(readFileSync(adapters('commerce-lock-plans.json'), 'utf8')) as Record<string, string>;
    expect(plans.commerce_lock_stock_warehouse_update).toBe(
      `SELECT warehouse_id FROM (${commercialOwnerProjectionSources.commerce_stock}) commerce_stock WHERE warehouse_id=? AND product_id=? FOR UPDATE`,
    );
    expect(plans.commerce_lock_stock_warehouse_update).toContain('FOR UPDATE');
  });

  it('backs both lock call sites with the owner contract and no inline literal', async () => {
    const text = await readFile(adapters('production-command-sources.ts'), 'utf8');
    expect(text.split(lockLiteral).length - 1).toBe(0);
    expect(text.split('COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE').length - 1).toBe(3); // import + 2 calls
    expect(text).toContain('lockReserveStock');
    expect(text).toContain('lockIssueStock');
    expect(text).toContain('nativeCommerceLock(COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE,db,[warehouse_id,product_id])');
  });
});

describe('commerce read-tail r13 posting receipt native cutover', () => {
  const cases = [
    {
      name: 'RD_POSTING_RECEIPT',
      wire: 'commerce_rd_posting_receipt',
      literal: 'SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>\'companyId\'=?',
      binds: 4,
      files: ['posting-setup.ts', 'sales-goods-posting-setup.ts', 'pos-startup-masters.ts', 'manufacturing-initial-physical-stock-masters.ts'],
    },
    {
      name: 'RD_POSTING_RECEIPT_RECORD',
      wire: 'commerce_rd_posting_receipt_record',
      literal: 'SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>\'companyId\'=?',
      binds: 5,
      files: ['pos-posting-setup.ts'],
    },
    {
      name: 'RD_MFG_INITIALIZED_RECEIPT',
      wire: 'commerce_rd_mfg_initialized_receipt',
      literal: 'SELECT 1 FROM command_receipts WHERE operation=\'commerce.manufacturing-posting-setup.initialize\' AND record_id=? AND authority_json::jsonb->>\'companyId\'=?',
      binds: 2,
      files: ['manufacturing-existing-posting-setup.ts'],
    },
    {
      name: 'RD_COMMAND_RECEIPT',
      wire: 'commerce_rd_command_receipt',
      literal: 'SELECT operation,record_id FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>\'companyId\'=?',
      binds: 3,
      files: ['purchase-boundary.ts'],
    },
    {
      name: 'RD_FLOW_ASSIGN_RECEIPT',
      wire: 'commerce_rd_flow_assign_receipt',
      literal: 'SELECT 1 FROM command_receipts WHERE command_id=? AND operation=\'flow.assign\' AND record_id=? AND actor_id=? AND authority_json::jsonb->>\'companyId\'=?',
      binds: 4,
      files: ['workflow-purchases.ts'],
    },
  ] as const;

  it('registers byte-identical receipts and the posting-absence guard in Rust and the TS bridge', () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    const bridge = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    for (const { name, wire, literal, binds } of cases) {
      expect(plans).toContain(`pub const ${name}: &str = "${wire}";`);
      expect(plans).toContain(`"${literal}"`);
      expect(plans).toContain(`kind: ${name},`);
      expect(plans).toContain(`${binds}usize`);
      // Lane731 P1 cutover: all receipt bridge consts retired; every prod
      // caller carries its exact wire literal (Rust mirrors unchanged).
      expect(bridge).not.toContain(`export const ${name} = '${wire}';`);
    }
    expect(plans).toContain("pub const RD_GUARD_POSTING_ABSENT: &str = \"commerce_rd_guard_posting_absent\";");
    expect(plans).toContain('"NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)"');
    expect(bridge).not.toContain("export const RD_GUARD_POSTING_ABSENT = 'commerce_rd_guard_posting_absent';");
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(plans).toContain("pub const RD_POSTING_HISTORY_STATE: &str = \"commerce_rd_posting_history_state\";");
    // Lane472 P1 cutover round4: RD_POSTING_HISTORY_STATE bridge const
    // retired; posting-setup.ts carries its exact wire literal now.
    expect(bridge).not.toContain("export const RD_POSTING_HISTORY_STATE = 'commerce_rd_posting_history_state';");
  });

  it('rewires every call site and deletes the shared receipt literals', async () => {
    const shared = await readFile(adapters('guarded-source-dedupe-sql.ts'), 'utf8');
    expect(shared).not.toContain('SELECT 1 FROM command_receipts');
    for (const { name, wire, literal, files } of cases) {
      for (const file of files) {
        const text = await readFile(adapters(file), 'utf8');
        expect(text, `${name} retired literal in ${file}`).not.toContain(literal);
        // Lane472 P1 cutover round4: posting-setup.ts carries the receipt
        // wire literal. Lane731 P1 cutover: every remaining caller does too.
        expect(text, `${name} native delegation in ${file}`).toContain(`'${wire}'`);
      }
    }
    expect(await readFile(adapters('posting-setup.ts'), 'utf8')).toContain(
      "nativeCommerceReadFirst('commerce_rd_posting_receipt',[key,operation,actor.userId,actor.companyId],database)",
    );
    expect(await readFile(adapters('sales-goods-posting-setup.ts'), 'utf8')).toContain(
      "nativeCommerceReadFirst('commerce_rd_posting_receipt',[key,operation,actor.userId,actor.companyId],database)",
    );
    expect(existsSync(adapters('manufacturing-posting-setup.ts'))).toBe(false);
    expect(await readFile(adapters('manufacturing-posting-setup-sources.ts'), 'utf8')).not.toContain('RD_POSTING_RECEIPT_RECORD');
    expect(await readFile(adapters('pos-posting-setup.ts'), 'utf8')).toContain(
      "nativeCommerceReadFirst('commerce_rd_posting_receipt_record',[key,operation,actor.companyId,actor.userId,actor.companyId],database)",
    );
    expect(await readFile(adapters('manufacturing-existing-posting-setup.ts'), 'utf8')).toContain(
      "nativeCommerceReadFirst('commerce_rd_mfg_initialized_receipt',[actor.companyId,actor.companyId],database)",
    );
    expect(await readFile(adapters('purchase-boundary.ts'), 'utf8')).toContain(
      "nativeCommerceReadFirst<{operation:string;record_id:string}>('commerce_rd_command_receipt',[command.key,actor.userId,actor.companyId],database)",
    );
    expect(await readFile(adapters('workflow-purchases.ts'), 'utf8')).toContain(
      "nativeCommerceReadFirst('commerce_rd_flow_assign_receipt',[command.key,id,actor.userId,actor.companyId],database)",
    );
    for (const file of ['posting-setup.ts', 'sales-goods-posting-setup.ts', 'pos-posting-setup.ts']) {
      expect(await readFile(adapters(file), 'utf8'), `${file} absent guard`).toContain(
        'nativeCommerceGuard(database,',
      );
    }
    for (const file of ['sales-goods-posting-setup.ts', 'pos-posting-setup.ts']) {
      expect(await readFile(adapters(file), 'utf8'), `${file} absent kind`).toContain("'commerce_rd_guard_posting_absent'");
      expect(await readFile(adapters(file), 'utf8'), `${file} absent kind`).not.toContain('RD_GUARD_POSTING_ABSENT');
    }
    // Lane472 P1 cutover round4: posting-setup.ts carries the guard wire
    // literal. Lane731 P1 cutover: the bridge const is retired entirely.
    expect(await readFile(adapters('posting-setup.ts'), 'utf8'), 'posting-setup.ts absent kind').toContain("'commerce_rd_guard_posting_absent'");
    expect(await readFile(adapters('manufacturing-posting-setup-sources.ts'), 'utf8'), 'manufacturing-posting-setup-sources.ts absent guard').not.toContain('nativeCommerceGuard(database,');
  });
});

describe('commerce read-tail r14 projection guard / adapter pair dedupe', () => {
  const guards = [
    {
      name: 'COMMERCE_PURCHASE_ORDER_VERSION_GUARD_SQL',
      rd: 'RD_GUARD_PURCHASE_ORDER_VERSION',
      wire: 'commerce_rd_guard_purchase_order_version',
      binds: 6,
      literal: "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND state=? AND kind='purchase' AND branch_id IS NOT DISTINCT FROM ? AND department_id IS NOT DISTINCT FROM ?)",
      file: 'records-employee-requests-owned-facts.ts',
      call: 'nativeCommerceGuard(database, key, value, RD_GUARD_PURCHASE_ORDER_VERSION',
      uses: 2,
    },
    {
      name: 'COMMERCE_RETURN_INVOICE_UNREJECTED_GUARD_SQL',
      rd: 'RD_GUARD_RETURN_INVOICE_UNREJECTED',
      wire: 'commerce_rd_guard_return_invoice_unrejected',
      binds: 1,
      literal: "NOT EXISTS(SELECT 1 FROM commerce_returns WHERE invoice_id=? AND status!='rejected')",
      file: 'finance-close-source.ts',
      call: null,
      uses: 0,
    },
  ] as const;

  it('keeps one byte-identical literal per shared guard constant', async () => {
    const shared = await readFile(adapters('guarded-source-dedupe-sql.ts'), 'utf8');
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    const bridge = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    for (const { name, rd, wire, binds, literal } of guards) {
      expect(plans, name).toContain(`pub const ${rd}: &str = "${wire}";`);
      expect(plans, name).toContain(`"${literal}"`);
      expect(plans, name).toContain(`kind: ${rd},`);
      expect(plans, name).toContain(`${binds}usize`);
      // Lane560 P1 cutover FINAL: RD_GUARD_RETURN_INVOICE_UNREJECTED bridge
      // const retired; both prod callers carry the exact wire literal.
      if (name !== 'COMMERCE_PURCHASE_ORDER_VERSION_GUARD_SQL') expect(bridge, name).not.toContain(`export const ${rd} = '${wire}';`);
      expect(shared.split(literal).length - 1, name).toBe(0);
      expect(shared, name).not.toContain(name);
    }
    expect(plans).toContain('pub const RD_FULFILLMENT_ORDER_ID: &str = "commerce_rd_fulfillment_order_id";');
    expect(plans).toContain('"SELECT f.order_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?"');
    expect(plans).toContain('kind: RD_FULFILLMENT_ORDER_ID,');
    expect(bridge).not.toContain("export const RD_FULFILLMENT_ORDER_ID = 'commerce_rd_fulfillment_order_id';");
    const projection = await readFile(adapters('projection-source-dedupe-sql.ts'), 'utf8');
    expect(projection.split('SELECT f.order_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?').length - 1).toBe(0);
    expect(projection).not.toContain('COMMERCE_FULFILLMENT_ORDER_ID_SQL');
  });

  it('backs every call site with its constant and keeps prepares independent', async () => {
    for (const { name, literal, file, call, uses } of guards) {
      // The purchase-order guard's only TS call sites were in the retired
      // records-employee-requests-owned-facts adapter pair; the native
      // employee-request-order module and read-plan kind own it now.
      if (name === 'COMMERCE_PURCHASE_ORDER_VERSION_GUARD_SQL') {
        expect(existsSync(adapters(file)), `${name} retired adapter`).toBe(false);
        expect(existsSync(adapters(`../public/${file}`)), `${name} retired public barrel`).toBe(false);
        continue;
      }
      const text = await readFile(adapters(file), 'utf8');
      expect(text.split(literal).length - 1, `${name} inline in ${file}`).toBe(0);
      expect(text, `${name} native kind in ${file}`).toContain("'commerce_rd_guard_return_invoice_unrejected'");
      expect(text, `${name} native kind in ${file}`).not.toContain('RD_GUARD_RETURN_INVOICE_UNREJECTED');
      if (call) expect(text.split(call).length - 1, `${name} call sites`).toBe(uses);
    }
    const withholding = await readFile(adapters('finance-withholding-source.ts'), 'utf8');
    expect(withholding.split(guards[1].literal).length - 1).toBe(0);
    expect(withholding).toContain("'commerce_rd_guard_return_invoice_unrejected'");
    expect(withholding).not.toContain('RD_GUARD_RETURN_INVOICE_UNREJECTED');

    for (const file of ['commerce.ts', 'workflow-flow-routing-facts.ts']) {
      const text = await readFile(adapters(file), 'utf8');
      expect(text.split('SELECT f.order_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?').length - 1, file).toBe(0);
      expect(text).toContain("'commerce_rd_fulfillment_order_id'");
      if (file !== 'commerce.ts') expect(text).not.toContain('RD_FULFILLMENT_ORDER_ID');
    }
    const finance = await readFile(adapters('finance-record-sources.ts'), 'utf8');
    expect(finance.split('SELECT company_id,id FROM finance_payments WHERE FALSE').length - 1).toBe(0);
    expect(finance.split('COMMERCE_PAYMENT_EMPTY_SOURCE_SQL').length - 1).toBe(0);
    expect(finance.split('supplierBatchHead("company_id,id"').length - 1).toBe(0);
    expect(finance.split('SELECT ').length - 1).toBe(0);
    expect(finance).toContain('commerceFinanceRecordSource');
    expect(finance).toContain('commerce_rd_finance_record_sales_invoice');

    const attachment = await readFile(adapters('attachment-read-sources.ts'), 'utf8');
    expect(attachment.split('EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)').length - 1).toBe(0); // both fragments now owned by the native source-image kinds
    expect(attachment.split('EXISTS(SELECT 1 FROM commerce_returns r WHERE r.id=child.return_id AND r.order_id=o.id AND r.company_id=o.company_id)').length - 1).toBe(0); // parent guards now owned by the native source-image kinds
    expect(attachment.split('FULFILLMENT_LINE_PARENT_GUARD').length - 1).toBe(0);
    expect(attachment.split('RETURN_LINE_PARENT_GUARD').length - 1).toBe(0);
    expect(attachment).toContain("'commerce_rd_attachment_source_image_purchase'");
    expect(attachment).toContain('nativeCommerceReadFirst<Native>(kind,[id,companyId],database,readActor)');
    expect(attachment).toContain('{userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}');
    expect(attachment.split('nativeCommerceReadFirst').length - 2).toBe(attachment.split(',database,readActor)').length - 1);
    const inventoryAttachment = await readFile(adapters('inventory-attachment-sources.ts'), 'utf8');
    expect(inventoryAttachment).toContain('{userId:input.actor.userId,companyId:input.actor.companyId,assignmentId:input.actor.assignmentId}');
    expect(inventoryAttachment.split('nativeCommerceReadFirst').length - 2).toBe(4);
    expect(inventoryAttachment.split(',database,readActor)').length - 1).toBe(4);
  });
});

describe('commerce read-tail r15 settlement / schema-ready dedupe', () => {
  const SALES_PACKAGE_SQL: Record<string, string> = {
    commerce_rd_sales_package_orders: "SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')",
    commerce_rd_sales_package_deliveries: "SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales'",
    commerce_rd_sales_package_delivery_lines: "SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales'",
    commerce_rd_sales_package_returns: "SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales'",
    commerce_rd_sales_package_return_lines: "SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales'",
    commerce_rd_sales_package_return_lots: "SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales'",
    commerce_rd_sales_package_goods_valuations: "SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales'",
    commerce_rd_sales_package_invoice_carrying: "SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales'",
    commerce_rd_sales_package_warehouses: 'SELECT id,company_id,branch_id,status FROM commerce_warehouses',
    commerce_rd_sales_package_products: 'SELECT id,company_id,item_type,tracking_mode,status FROM commerce_products',
    commerce_rd_sales_package_stock: 'SELECT * FROM commerce_stock',
    commerce_rd_sales_package_stock_moves: 'SELECT * FROM commerce_stock_moves',
    commerce_rd_sales_package_return_stock_moves: 'SELECT * FROM commerce_return_stock_moves',
  };
  const ECOMMERCE_SETTLEMENT_SQL: Record<string, string> = {
    commerce_rd_ecommerce_settlement_orders: "SELECT native.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native WHERE native.id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    commerce_rd_ecommerce_settlement_deliveries: "SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    commerce_rd_ecommerce_settlement_delivery_lines: "SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    commerce_rd_ecommerce_settlement_returns: "SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    commerce_rd_ecommerce_settlement_return_lines: "SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)",
    commerce_rd_ecommerce_settlement_return_lots: "SELECT native.* FROM (SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_line_id IN (SELECT id FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line WHERE line.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source))",
    commerce_rd_ecommerce_settlement_goods_valuations: "SELECT native.* FROM (SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.fulfillment_id IN (SELECT id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)",
    commerce_rd_ecommerce_settlement_invoice_carrying: "SELECT native.* FROM (SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.invoice_id IN (SELECT invoice_id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)",
  };

  it('renders byte-identical ecommerce settlement SQL from native kinds', async () => {
    const base = await listen(req => {
      if (!req.url?.endsWith('/commerce/command-plan')) return { status: 404, value: {} };
      const { kind } = JSON.parse(req.body) as { kind: string };
      const sql = SALES_PACKAGE_SQL[kind] ?? ECOMMERCE_SETTLEMENT_SQL[kind];
      return sql
        ? { status: 200, value: { data: { statements: [{ sql, values: [] }] } } }
        : { status: 404, value: {} };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    const s = await salesCommerceSettlementSourcesAsync();
    const e = await ecommerceCommerceSettlementSourcesAsync();
    // The eight restricted fragments are owned by the native ecommerce
    // settlement kinds; the TS by-order renderer is retired. Byte-parity
    // oracle: the exact literals the retired composition rendered.
    expect(e.orders).toBe(
      "SELECT native.* FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native WHERE native.id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    );
    expect(e.deliveries).toBe(
      "SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    );
    expect(e.deliveryLines).toBe(
      "SELECT native.* FROM (SELECT line.*,delivery.order_id,original.product_id FROM commerce_fulfillment_lines line JOIN commerce_fulfillments delivery ON delivery.id=line.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id LEFT JOIN commerce_order_lines original ON original.id=line.order_line_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    );
    expect(e.returns).toBe(
      "SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)",
    );
    expect(e.returnLines).toBe(
      "SELECT native.* FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)",
    );
    expect(e.returnLots).toBe(
      "SELECT native.* FROM (SELECT allocation.* FROM commerce_return_lot_allocations allocation JOIN commerce_return_lines line ON line.id=allocation.return_line_id JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.return_line_id IN (SELECT id FROM (SELECT line.* FROM commerce_return_lines line JOIN commerce_returns returned ON returned.id=line.return_id LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') line WHERE line.return_id IN (SELECT id FROM (SELECT native.* FROM (SELECT returned.*,parent.company_id source_company,parent.branch_id source_branch,parent.department_id source_department,parent.kind order_kind,parent.party_id,parent.warehouse_id,parent.currency order_currency FROM commerce_returns returned LEFT JOIN commerce_orders parent ON parent.id=returned.order_id WHERE returned.kind='customer_return' OR parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source))",
    );
    expect(e.goodsValuations).toBe(
      "SELECT native.* FROM (SELECT valuation.*,parent.company_id source_company FROM commerce_goods_valuations valuation JOIN commerce_fulfillments delivery ON delivery.id=valuation.fulfillment_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.fulfillment_id IN (SELECT id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)",
    );
    expect(e.invoiceCarrying).toBe(
      "SELECT native.* FROM (SELECT carrying.*,parent.company_id source_company FROM commerce_invoice_goods_carrying carrying JOIN commerce_fulfillments delivery ON delivery.invoice_id=carrying.invoice_id JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.invoice_id IN (SELECT invoice_id FROM (SELECT native.* FROM (SELECT delivery.*,parent.company_id,parent.branch_id,parent.department_id,parent.party_id,parent.kind order_kind,parent.currency order_currency,parent.warehouse_id FROM commerce_fulfillments delivery JOIN commerce_orders parent ON parent.id=delivery.order_id WHERE parent.kind='sales') native WHERE native.order_id IN (SELECT native.id FROM (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) native JOIN (SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart) root ON root.order_id=native.id AND root.company_id=native.company_id)) source)",
    );
    for (const key of ['warehouses', 'products', 'stock', 'stockMoves', 'returnStockMoves'] as const)
      expect(e[key], key).toBe(s[key]);
    // The Sales lines fragment is owned by the native read plan; the TS
    // async factory is retired, so e.lines is not asserted here.
    expect(readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8')).toContain("SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')");
    expect(readFileSync(adapters('sales-package-sources.ts'), 'utf8')).toContain('salesCommerceSettlementSourcesAsync');
    expect(readFileSync(adapters('supply-package-sources.ts'), 'utf8')).not.toContain('supplyCommerceSettlementSourcesAsync');
    expect(existsSync(adapters('read-tail-r15-dedupe-sql.ts'))).toBe(false);
    expect(readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8')).toContain('fn ecommerce_settlement_source_fragments_keep_their_exact_literals()');
  });

  it('owns byte-identical schema-ready probes as native command-plan kinds', () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql] of [
      ['RD_BILLING_TEST_FINANCE_SCHEMA', 'commerce_rd_billing_test_finance_schema', "SELECT to_regclass('billing_test_finance_documents') IS NOT NULL ready"],
      ['RD_MFG_EXISTING_POSTING_SCHEMA', 'commerce_rd_mfg_existing_posting_schema', "SELECT to_regclass('commerce_mfg_existing_posting_confirmations') IS NOT NULL ready"],
    ]) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      // Lane479 P1 cutover round5: RD_MFG_EXISTING_POSTING_SCHEMA bridge const
      // retired; manufacturing-existing-posting-setup carries the wire literal.
      // Lane527 P1 cutover round14: RD_BILLING_TEST_FINANCE_SCHEMA bridge const
      // retired; billing-test-finance-ready carries the wire literal.
      if (kind === 'RD_MFG_EXISTING_POSTING_SCHEMA' || kind === 'RD_BILLING_TEST_FINANCE_SCHEMA')
        expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
          `export const ${kind} = '${wire}';`,
        );
      else
        expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).toContain(
          `export const ${kind} = '${wire}';`,
        );
    }
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(plans).toContain('fn schema_ready_probes_keep_their_exact_literals()');
    expect(existsSync(adapters('read-tail-r15-dedupe-sql.ts'))).toBe(false);
  });

  it('keeps one literal per shared helper and leaves no inline duplicates or locks changed', async () => {
    expect(existsSync(adapters('read-tail-r15-dedupe-sql.ts'))).toBe(false);

    const sources = await readFile(adapters('ecommerce-package-sources.ts'), 'utf8');
    // All eight restricted fragments are planned from native kinds; no SQL
    // text and no by-order renderer remains in TypeScript.
    expect(sources.split('SELECT ').length - 1).toBe(0);
    expect(sources.split('COMMERCE_SETTLEMENT_BY_ORDER_SQL').length - 1).toBe(0);
    for (const wire of ['commerce_rd_ecommerce_settlement_orders', 'commerce_rd_ecommerce_settlement_deliveries', 'commerce_rd_ecommerce_settlement_delivery_lines', 'commerce_rd_ecommerce_settlement_returns', 'commerce_rd_ecommerce_settlement_return_lines', 'commerce_rd_ecommerce_settlement_return_lots', 'commerce_rd_ecommerce_settlement_goods_valuations', 'commerce_rd_ecommerce_settlement_invoice_carrying'])
      expect(sources, wire).toContain(`'${wire}'`);
    expect(sources).toContain('nativeCommerceReadPlan(kind, [])');
    expect(sources).not.toContain('LOCK TABLE');

    const mfg = await readFile(adapters('manufacturing-existing-posting-setup.ts'), 'utf8');
    expect(mfg).not.toContain('to_regclass');
    expect(mfg.split("nativeCommerceReadFirst<boolean>('commerce_rd_mfg_existing_posting_schema', [], database)").length - 1).toBe(1);
    expect(mfg.split('COMMERCE_LOCK_MFG_CONFIRMATION_WRITER').length - 1).toBe(2);

    const billing = await readFile(adapters('billing-test-finance-ready.ts'), 'utf8');
    expect(billing).not.toContain('to_regclass');
    expect(billing.split("nativeCommerceReadFirst<{ready:boolean}>('commerce_rd_billing_test_finance_schema',[],registeredDatabases(env,'h003').write)").length - 1).toBe(1);
    expect(billing).not.toContain('RD_BILLING_TEST_FINANCE_SCHEMA');
  });

  it('owns the legacy attachment scope read as a native kind with no TypeScript SQL', async () => {
    const sql =
      'SELECT company_id,branch_id branch_id,department_id department_id,version FROM commerce_orders WHERE id=?';
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain(
      'pub const RD_LEGACY_ATTACHMENT_SCOPE: &str = "commerce_rd_legacy_attachment_scope";',
    );
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_LEGACY_ATTACHMENT_SCOPE,');
    expect(plans).toContain('fn legacy_attachment_scope_keeps_its_exact_literal()');
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    // Lane527 P1 cutover round14: RD_LEGACY_ATTACHMENT_SCOPE bridge const
    // retired; attachment-migration-owner carries the exact wire literal.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_LEGACY_ATTACHMENT_SCOPE = 'commerce_rd_legacy_attachment_scope';",
    );
    const source = await readFile(adapters('attachment-migration-owner.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).not.toContain('descriptors');
    expect(source).toContain('"commerce_order_delivery":\'commerce_rd_legacy_attachment_scope\'');
    expect(source).not.toContain('RD_LEGACY_ATTACHMENT_SCOPE');
    expect(source).toContain(
      'nativeCommerceReadFirst<{company_id:string;branch_id:string|null;department_id:string|null;version:number}>(ownerKind,[id],db)',
    );
    expect(source).toContain('if(!ownerKind)return Promise.resolve(null)');
  });

  it('owns the expense-posting prerequisite settings source as a native kind', async () => {
    const sql = 'SELECT to_jsonb(s)::text source FROM commerce_settings s WHERE s.company_id=?';
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE: &str =');
    expect(plans).toContain('"commerce_rd_expense_prerequisite_settings_source"');
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE,');
    expect(plans).toContain('fn expense_prerequisite_settings_source_keeps_its_exact_literal()');
    // Lane548 P1 cutover round18: bridge const retired; the caller carries the wire literal.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_EXPENSE_PREREQUISITE_SETTINGS_SOURCE = 'commerce_rd_expense_prerequisite_settings_source';",
    );
    const source = await readFile(adapters('expense-posting-prerequisite-sources.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).toContain(
      "nativeCommerceReadFirst<{source:string}>('commerce_rd_expense_prerequisite_settings_source',[actor.companyId],database)",
    );
  });

  it('keeps Supplier Bill receipt IDs in the same-connection Rust reader only', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('fn supplier_bill_receipt_ids_have_no_http_plan()');
    expect(plans).toContain('pub async fn supplier_bill_receipt_ids(');
    expect(plans).toContain('sqlx::query_scalar(SUPPLIER_BILL_RECEIPT_IDS_SQL)');
    expect(plans).toContain('.fetch_all(connection)');
    const publicSource = await readFile(adapters('../public/native_commerce_read_sql.rs'), 'utf8');
    expect(publicSource).toContain('supplier_bill_receipt_ids');
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain('RD_SUPPLIER_BILL_RECEIPT_IDS');
    // Lane527 P1 cutover round14: RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS and
    // RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS_ACTIVE bridge consts retired;
    // supplier-bill-receipts carries the exact wire literals.
    const bridgeText = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    expect(bridgeText).not.toContain("export const RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS = 'commerce_rd_supplier_bill_match_receipt_ids';");
    expect(bridgeText).not.toContain("export const RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS_ACTIVE = 'commerce_rd_supplier_bill_match_receipt_ids_active';");
    const receipts = await readFile(adapters('supplier-bill-receipts.ts'), 'utf8');
    expect(receipts).toContain("invoiceId === null ? 'commerce_rd_supplier_bill_match_receipt_ids' : 'commerce_rd_supplier_bill_match_receipt_ids_active'");
    expect(receipts).not.toContain('RD_SUPPLIER_BILL_MATCH_RECEIPT_IDS');
    expect(existsSync(adapters('supplier-bill-attachment-sources.ts'))).toBe(false);
    expect(existsSync(adapters('../public/supplier-bill-attachment-sources.ts'))).toBe(false);
  });

  it('owns both POS private-image product reads as native kinds', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql] of [
      ['RD_POS_PRODUCT_VERSION', 'commerce_rd_pos_product_version', 'SELECT version FROM commerce_products WHERE id=? AND company_id=?'],
      ['RD_POS_PRODUCT_IMAGE', 'commerce_rd_pos_product_image', 'SELECT to_jsonb(product)::text image FROM commerce_products product WHERE product.id=? AND product.company_id=?'],
    ]) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      // Lane513 P1 cutover round12: POS image bridge consts retired; the
      // pos-images-facts call sites carry the exact wire literals.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn pos_image_product_reads_keep_their_exact_literals()');
    const source = await readFile(adapters('pos-images-facts.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).toContain(
      "nativeCommerceReadFirst<{version:number}>('commerce_rd_pos_product_version',[facts.productId,facts.companyId],db)",
    );
    expect(source).toContain(
      "nativeCommerceReadFirst<string>('commerce_rd_pos_product_image',[productId,companyId],db)",
    );
    expect(source).toContain('COMMERCE_LOCK_PRODUCT_WRITER');
    expect(source).toContain('nativeCommerceLock(COMMERCE_LOCK_PRODUCT_WRITER,db)');
  });

  it('owns both landed-cost reads as native kinds with no inline SQL', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql] of [
      ['RD_LANDED_COST_RECEIPT_LINES', 'commerce_rd_landed_cost_receipt_lines', 'SELECT fl.*,ol.product_id,p.tracking_mode FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.fulfillment_id=? ORDER BY ol.ordinal'],
      ['RD_LANDED_COST_POSTING_CONFIG', 'commerce_rd_landed_cost_posting_config', 'SELECT chart_id,inventory_account_id FROM commerce_settings WHERE company_id=?'],
    ]) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn landed_cost_reads_keep_their_exact_literals()');
  });

  it('owns the transit EXISTS guards as native command-plan kinds', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql] of [
      ['RD_TRANSIT_ACTIVE_LOCATION', 'commerce_rd_transit_active_location', "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active')"],
      ['RD_TRANSIT_PRODUCT_VERSION', 'commerce_rd_transit_product_version', "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND version=?)"],
    ]) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      // Lane479 P1 cutover round5: transit bridge consts retired; the
      // inventory-transit call site carries the exact wire literals.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn transit_guard_predicates_keep_their_exact_literals()');
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).toContain(
      'export async function nativeCommerceReadPlan(',
    );
    const source = await readFile(adapters('inventory-transit-sources.ts'), 'utf8');
    expect(source).not.toContain('EXISTS(SELECT');
    expect(source).not.toContain('SELECT ');
    expect(source).toContain("ownerGuard(db,key,value,'commerce_rd_transit_active_location',[value2,company_id,value3])");
    expect(source).toContain("ownerGuard(db,key,value,'commerce_rd_transit_product_version',[product_id,companyId,product_version])");
    expect(source).toContain("nativeCommerceReadFirst<Row>('commerce_rd_stock_by_warehouse_product',[target_warehouse_id,product_id],db)");
    expect(source).toContain('return nativeCommerceGuard(db,key,value,kind,args);');
  });

  it('owns the POS full active-warehouses read as a native kind', async () => {
    const sql =
      "SELECT * FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name";
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_POS_WAREHOUSES_ALL: &str = "commerce_rd_pos_warehouses_all";');
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_POS_WAREHOUSES_ALL,');
    expect(plans).toContain('fn pos_warehouses_all_keeps_its_exact_literal()');
    // Lane531 P1 cutover round15: RD_POS_WAREHOUSES_ALL bridge const
    // retired; pos-facts.ts carries the exact wire literal now.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_POS_WAREHOUSES_ALL = 'commerce_rd_pos_warehouses_all';",
    );
    const source = await readFile(adapters('pos-facts.ts'), 'utf8');
    expect(source).not.toContain(sql);
    expect(source).not.toContain('RD_POS_WAREHOUSES_ALL');
    expect(source).toContain(
      "nativeCommerceReadAll<SqlValueRow>('commerce_rd_pos_warehouses_all',[facts.company,facts.branch,facts.branch2],db)",
    );
    expect(source).not.toContain('COUNT(DISTINCT p.id)::int count');
  });

  it('owns the POS active-product count read as a native kind', async () => {
    const sql =
      'SELECT COUNT(DISTINCT p.id)::int count FROM commerce_products p JOIN (SELECT "product_id","company_id","barcode","category","kind","station","recipe_json","modifiers_json","tax_inclusive","version","enabled","image_id" FROM pos_catalog) c ON c.product_id=p.id AND c.enabled=true JOIN (SELECT "register_id","product_id","enabled" FROM pos_register_catalog) rc ON rc.product_id=p.id AND rc.enabled=true JOIN (SELECT "id","company_id","branch_id","warehouse_id","name","mode","active","version" FROM pos_registers) r ON r.id=rc.register_id WHERE p.company_id=? AND p.status=\'active\' AND r.active=true AND (?::text IS NULL OR r.branch_id=?)';
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_POS_ACTIVE_PRODUCT_COUNT: &str = "commerce_rd_pos_active_product_count";');
    expect(plans).toContain(`"${sql.replace(/"/g, '\\"')}"`);
    expect(plans).toContain('kind: RD_POS_ACTIVE_PRODUCT_COUNT,');
    expect(plans).toContain('fn pos_active_product_count_keeps_its_exact_literal()');
    const source = await readFile(adapters('pos-facts.ts'), 'utf8');
    expect(source).not.toContain(sql);
    expect(source).not.toContain('RD_POS_ACTIVE_PRODUCT_COUNT');
    expect(source).not.toContain('one(db');
    expect(source).toContain(
      "nativeCommerceReadFirst<SqlValueRow>('commerce_rd_pos_active_product_count',[facts.company,facts.branch,facts.branch2],db)",
    );
  });

  it('owns the existing-posting confirmation image read as a native kind', async () => {
    const sql =
      'SELECT to_jsonb(s)::text image FROM commerce_mfg_existing_posting_confirmations s WHERE company_id=?';
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain(
      'pub const RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE: &str =',
    );
    expect(plans).toContain('"commerce_rd_mfg_existing_posting_confirmation_image"');
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,');
    expect(plans).toContain('fn mfg_posting_confirmation_image_keeps_its_exact_literal()');
    // Lane479 P1 cutover round5: bridge const retired; call site literal below.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE = 'commerce_rd_mfg_existing_posting_confirmation_image';",
    );
    const source = await readFile(adapters('manufacturing-existing-posting-setup.ts'), 'utf8');
    expect(source).not.toContain(sql);
    expect(source).toContain(
      "nativeCommerceReadFirst<string>('commerce_rd_mfg_existing_posting_confirmation_image',[companyId],database)",
    );
    expect(source).not.toContain('SELECT to_jsonb(r)::text image FROM command_receipts r WHERE');
    expect(source).toContain("'commerce_rd_mfg_existing_receipt_image'");
  });

  it('owns the sales delivery-notification line read as a native kind', async () => {
    const sql =
      'SELECT p.sku,fl.quantity_milli,p.unit FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id JOIN commerce_products p ON p.id=ol.product_id WHERE fl.fulfillment_id=? ORDER BY ol.ordinal';
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_SALES_NOTIFICATION_LINES: &str = "commerce_rd_sales_notification_lines";');
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_SALES_NOTIFICATION_LINES,');
    expect(plans).toContain('fn sales_notification_lines_keep_their_exact_literal()');
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_SALES_NOTIFICATION_LINES = 'commerce_rd_sales_notification_lines';",
    );
    const source = await readFile(adapters('sales-order-sources.ts'), 'utf8');
    expect(source).not.toContain(sql);
    // Wave15 commerce cuts deleted both notification call sites from this
    // file; the kinds stay owned by the native registry and bridge above.
    expect(source).not.toContain('RD_SALES_NOTIFICATION_LINES');
    expect(source).not.toContain('financeProjectionSources.finance_parties');
    expect(source).not.toContain('RD_SALES_DELIVERY_NOTIFICATION_FACTS');
    // Lane537 P1 cutover round16: RD_SALES_ORDER_WORK_ROWS and
    // RD_SALES_GOODS_POSTING_DOCUMENT_STATE bridge consts retired; the
    // sales-order-sources and sales-goods-posting-setup call sites carry
    // the exact wire literals.
    expect(source).toContain("'commerce_rd_sales_order_work_rows'");
    expect(source).not.toContain('RD_SALES_ORDER_WORK_ROWS');
    const bridgeText = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    expect(bridgeText).not.toContain("export const RD_SALES_ORDER_WORK_ROWS = 'commerce_rd_sales_order_work_rows';");
    expect(bridgeText).not.toContain("export const RD_SALES_GOODS_POSTING_DOCUMENT_STATE = 'commerce_rd_sales_goods_posting_document_state';");
    const goodsSource = readFileSync(adapters('sales-goods-posting-setup.ts'), 'utf8');
    expect(goodsSource).toContain("'commerce_rd_sales_goods_posting_document_state'");
    expect(goodsSource).not.toContain('RD_SALES_GOODS_POSTING_DOCUMENT_STATE');
  });

  it('owns the purchase-control source and return-line reads as native kinds', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql, binds] of [
      ['RD_PURCHASE_CONTROL_ORDER', 'commerce_rd_purchase_control_order', 'SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id FROM commerce_orders o WHERE o.id=?', 1],
      ['RD_PURCHASE_CONTROL_INVOICE', 'commerce_rd_purchase_control_invoice', 'SELECT DISTINCT o.id,o.kind,o.company_id,o.branch_id,o.department_id FROM commerce_orders o JOIN commerce_fulfillments f ON f.order_id=o.id WHERE f.invoice_id=?', 1],
      ['RD_PURCHASE_CONTROL_RETURN_LINES', 'commerce_rd_purchase_control_return_lines', 'SELECT r.id,EXISTS(SELECT 1 FROM commerce_return_lines rl JOIN commerce_fulfillment_lines fl ON fl.id=rl.fulfillment_line_id JOIN commerce_order_lines ol ON ol.id=fl.order_line_id WHERE rl.return_id=r.id AND ol.item_type!=\'service\') has_stock FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id WHERE o.id=? AND o.company_id=? AND (? IS NULL OR o.branch_id=?) AND (? IS NULL OR o.department_id=?)', 6],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      expect(plans).toContain(`${binds}usize`);
      // Lane506 P1 cutover round10: purchase-control bridge consts retired.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn purchase_control_reads_keep_their_exact_literals()');
    const source = await readFile(adapters('purchase-controls.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).toContain("target.type === \"invoice\" ? 'commerce_rd_purchase_control_invoice' : 'commerce_rd_purchase_control_order'");
    expect(source).toContain("nativeCommerceReadAll<{id:string;has_stock:boolean|number}>('commerce_rd_purchase_control_return_lines',[orderId,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],database)");
  });

  it('owns the initial-count warehouse and stock-product master reads', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql] of [
      ['RD_INITIAL_COUNT_WAREHOUSES', 'commerce_rd_initial_count_warehouses', "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?) ORDER BY name,id"],
      ['RD_INITIAL_COUNT_STOCK_PRODUCT', 'commerce_rd_initial_count_stock_product', "SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND item_type='stock'"],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      // Lane483 P1 cutover round6: initial-count bridge consts retired; the
      // initial-physical-stock-count call site carries the exact wire literals.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn initial_count_master_reads_keep_their_exact_literals()');
    const source = await readFile(adapters('initial-physical-stock-count-sources.ts'), 'utf8');
    expect(source).not.toContain('SELECT id,name,branch_id FROM commerce_warehouses');
    expect(source).not.toContain("SELECT * FROM commerce_products WHERE id=? AND company_id=? AND status='active' AND item_type='stock'");
    expect(source).toContain("nativeCommerceReadAll<CountRow>('commerce_rd_initial_count_warehouses',[actor.companyId,actor.branchId,actor.branchId],database)");
    expect(source).toContain("nativeCommerceReadFirst<CountRow>('commerce_rd_initial_count_stock_product',[productId,actor.companyId],database)");
    expect(source).toContain("nativeCommerceReadFirst<CountRow>('commerce_rd_initial_stock_source',[companyId],database)");
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_INITIAL_STOCK_SOURCE = 'commerce_rd_initial_stock_source';",
    );
    expect(source).toContain('return {warehouses,products};');
    expect(source).not.toContain('command_receipts');
  });

  it('owns the three PMS owner-local reads and the stock row-lock kind', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, sql] of [
      ['RD_PMS_PRODUCT_OPTIONS', 'commerce_rd_pms_product_options', "SELECT id,name FROM commerce_products WHERE company_id=? AND status='active'"],
      ['RD_PMS_WAREHOUSE_ID', 'commerce_rd_pms_warehouse_id', "SELECT id FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active'"],
      ['RD_PMS_PRODUCT_WAREHOUSE_SCOPE', 'commerce_rd_pms_product_warehouse_scope', "SELECT 1 FROM commerce_products p JOIN commerce_warehouses w ON w.id=? WHERE p.id=? AND p.company_id=? AND w.company_id=p.company_id AND w.branch_id=? AND p.status='active' AND w.status='active'"],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      // Lane497 P1 cutover round8: PMS bridge consts retired; pms-command-facts
      // carries the exact wire literals at the call sites below.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn pms_owner_local_reads_keep_their_exact_literals()');
    const source = await readFile(adapters('pms-command-facts.ts'), 'utf8');
    for (const sql of [
      "SELECT id,name FROM commerce_products WHERE company_id=? AND status='active'",
      "SELECT id FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND status='active'",
      "SELECT 1 FROM commerce_products p JOIN commerce_warehouses w ON w.id=? WHERE p.id=? AND p.company_id=? AND w.company_id=p.company_id AND w.branch_id=? AND p.status='active' AND w.status='active'",
    ]) expect(source).not.toContain(sql);
    expect(source).toContain("nativeCommerceReadAll<{\n            id: string;\n            name: string;\n        }>('commerce_rd_pms_product_options',[facts.companyId],db)");
    expect(source).toContain("nativeCommerceReadFirst<{id:string}>('commerce_rd_pms_warehouse_id',[facts.warehouseId,facts.companyId,facts.branchId],db)");
    expect(source).toContain("nativeCommerceReadFirst<{ '1': number }>('commerce_rd_pms_product_warehouse_scope',[facts.warehouseId,facts.productId,facts.companyId,facts.branchId],db)");
    expect(source).toContain("'commerce_rd_warehouse_branch_active'");
    for (const name of ['RD_PMS_PRODUCT_OPTIONS', 'RD_PMS_WAREHOUSE_ID', 'RD_PMS_PRODUCT_WAREHOUSE_SCOPE', 'RD_WAREHOUSE_BRANCH_ACTIVE']) expect(source, name).not.toContain(name);
    // Lane502 P1 cutover round9: pms-hospitality-setup-facts carries the
    // warehouse-branch-active wire literal too; its bridge const is retired.
    const hospitalitySource = await readFile(adapters('pms-hospitality-setup-facts.ts'), 'utf8');
    expect(hospitalitySource).toContain("'commerce_rd_warehouse_branch_active'");
    expect(hospitalitySource).not.toContain('RD_WAREHOUSE_BRANCH_ACTIVE');
    expect(source).toContain('COMMERCE_LOCK_STOCK_QUANTITY_UPDATE');
    expect(source).toContain('nativeCommerceLock(COMMERCE_LOCK_STOCK_QUANTITY_UPDATE,db,[facts.warehouseId,facts.productId])');
  });

  it('owns the attachment product source image as a native kind', async () => {
    const sql = 'SELECT to_jsonb(p)::text image FROM commerce_products p WHERE p.id=? AND p.company_id=?';
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_ATTACHMENT_PRODUCT_IMAGE: &str = "commerce_rd_attachment_product_image";');
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_ATTACHMENT_PRODUCT_IMAGE,');
    expect(plans).toContain('fn attachment_product_image_keeps_its_exact_literal()');
    // Lane479 P1 cutover round5: bridge const retired; call site literal below.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_ATTACHMENT_PRODUCT_IMAGE = 'commerce_rd_attachment_product_image';",
    );
    const source = await readFile(adapters('attachment-read-sources.ts'), 'utf8');
    expect(source).not.toContain(sql);
    expect(source).toContain("nativeCommerceReadFirst<string>('commerce_rd_attachment_product_image',[id,companyId],database,readActor)");
    expect(source).toContain('commerceAttachmentPosSourceImage(database,companyId,id)');
  });

  it('owns all executive order-evidence variants as four native metric plans', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, marker, binds] of [
      ['RD_EXEC_SALES_ORDERS_EVIDENCE', 'commerce_rd_exec_sales_orders_evidence', "o.state IN ('confirmed','partially_fulfilled','fulfilled') AND o.order_date BETWEEN ? AND ? AND o.currency=?", 16],
      ['RD_EXEC_SALES_CANCELLATIONS_EVIDENCE', 'commerce_rd_exec_sales_cancellations_evidence', "o.state='cancelled' AND o.updated_at>=? AND o.updated_at<?", 15],
      ['RD_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE', 'commerce_rd_exec_sales_cancellation_value_evidence', 'o.approved_by IS NOT NULL AND o.currency=?', 16],
      ['RD_EXEC_SALES_FULFILLMENT_EVIDENCE', 'commerce_rd_exec_sales_fulfillment_evidence', 'EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.order_id=o.id)', 15],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str =`);
      expect(plans).toContain(`"${wire}"`);
      expect(plans).toContain(marker);
      expect(plans).toContain(`kind: ${kind},`);
      expect(plans).toContain(`${binds}usize`);
      // Lane502 P1 cutover round9: executive evidence bridge consts retired;
      // executive-main-evidence-sources.ts carries the exact wire literals.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn executive_evidence_plans_cover_the_closed_metric_variants()');
    const source = await readFile(adapters('executive-main-evidence-sources.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).not.toContain('db.prepare(');
    for (const wire of ['commerce_rd_exec_sales_orders_evidence', 'commerce_rd_exec_sales_cancellations_evidence', 'commerce_rd_exec_sales_cancellation_value_evidence', 'commerce_rd_exec_sales_fulfillment_evidence']) expect(source, wire).toContain(`'${wire}'`);
    for (const name of ['RD_EXEC_SALES_ORDERS_EVIDENCE', 'RD_EXEC_SALES_CANCELLATIONS_EVIDENCE', 'RD_EXEC_SALES_CANCELLATION_VALUE_EVIDENCE', 'RD_EXEC_SALES_FULFILLMENT_EVIDENCE']) expect(source, name).not.toContain(name);
    expect(source).toContain('nativeCommerceReadAll<SalesOrderEvidenceRow>(orderEvidencePlan(metric)');
    expect(source).toContain("nativeCommerceReadAll<SalesFulfillmentEvidenceRow>('commerce_rd_exec_sales_fulfillment_evidence'");
    expect(source).toContain('EVIDENCE_CURSOR_INVALID');
    expect(source).toContain('factsSearchSalesOrderEvidence');
    expect(source).toContain('factsReadSalesFulfillmentEvidence');
  });

  it('owns the inline executive projection fragments as native source authority', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, marker] of [
      ['RD_PROJECTION_ORDER_LINES', 'commerce_rd_projection_order_lines', '\\"discount_bps\\",\\"item_type\\" FROM commerce_order_lines'],
      ['RD_PROJECTION_PRODUCTS', 'commerce_rd_projection_products', '\\"tracking_mode\\",\\"item_type\\" FROM commerce_products'],
      ['RD_PROJECTION_RETURN_LINES', 'commerce_rd_projection_return_lines', '\\"expected_subtotal_minor\\" FROM commerce_return_lines'],
      ['RD_PROJECTION_RETURN_LOT_ALLOCATIONS', 'commerce_rd_projection_return_lot_allocations', '\\"snapshot_version\\" FROM commerce_return_lot_allocations'],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str =`);
      expect(plans).toContain(`"${wire}"`);
      expect(plans).toContain(marker);
      expect(plans).toContain(`kind: ${kind},`);
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn executive_projection_fragments_keep_their_exact_literals()');
    expect(plans).toContain('assert_eq!(SOURCE_FRAGMENTS.len(), 73);');
    // The TS embedder plans the four fragments natively; no literal remains.
    const source = await readFile(adapters('inventory-executive-owner-projections.ts'), 'utf8');
    expect(source).toContain('inventoryExecutiveOwnerProjectionsAsync');
    expect(source).toContain('nativeCommerceReadPlan(kind, [])');
    for (const wire of ['commerce_rd_projection_order_lines', 'commerce_rd_projection_products', 'commerce_rd_projection_return_lines', 'commerce_rd_projection_return_lot_allocations'])
      expect(source, wire).toContain(`"${wire}"`);
    for (const literal of [
      'SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines',
      'SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products',
      'SELECT "id","return_id","fulfillment_line_id","product_id","quantity_milli","value_minor","subtotal_minor","tax_minor","ordinal","condition_code","condition_note","quality_due_date","expected_subtotal_minor" FROM commerce_return_lines',
      'SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations',
    ]) expect(source.split(literal).length - 1, literal).toBe(0);
    expect(source).not.toContain('commerce_order_lines: "SELECT');
    expect(source).toContain('"commerce_rd_dedupe_fulfillment_lines"');
  });

  it('plans the four executive projection fragments byte-identically through the native route', async () => {
    const sqlByKind: Record<string, string> = {
      commerce_rd_projection_order_lines: 'SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps","item_type" FROM commerce_order_lines',
      commerce_rd_projection_products: 'SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products',
      commerce_rd_projection_return_lines: 'SELECT "id","return_id","fulfillment_line_id","product_id","quantity_milli","value_minor","subtotal_minor","tax_minor","ordinal","condition_code","condition_note","quality_due_date","expected_subtotal_minor" FROM commerce_return_lines',
      commerce_rd_projection_return_lot_allocations: 'SELECT "id","return_line_id","fulfillment_allocation_id","lot_id","quantity_milli","value_minor","snapshot_quantity_milli","snapshot_value_minor","snapshot_version" FROM commerce_return_lot_allocations',
      commerce_rd_dedupe_fulfillment_lines: 'SELECT "id","fulfillment_id","order_line_id","quantity_milli","value_minor","subtotal_minor","tax_minor","stock_currency" FROM commerce_fulfillment_lines',
      commerce_rd_dedupe_fulfillments: 'SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments',
      commerce_rd_dedupe_returns: 'SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns',
      commerce_rd_dedupe_settings: 'SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings',
      commerce_rd_dedupe_warehouses: 'SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses',
    };
    const base = await listen(req => {
      if (!req.url?.endsWith('/commerce/command-plan')) return { status: 404, value: {} };
      const { kind } = JSON.parse(req.body) as { kind: string };
      const sql = sqlByKind[kind];
      return sql
        ? { status: 200, value: { data: { statements: [{ sql, values: [] }] } } }
        : { status: 404, value: {} };
    });
    process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = config(base);
    const projections = await inventoryExecutiveOwnerProjectionsAsync();
    expect(projections.commerce_order_lines).toBe(sqlByKind.commerce_rd_projection_order_lines);
    expect(projections.commerce_products).toBe(sqlByKind.commerce_rd_projection_products);
    expect(projections.commerce_return_lines).toBe(sqlByKind.commerce_rd_projection_return_lines);
    expect(projections.commerce_return_lot_allocations).toBe(sqlByKind.commerce_rd_projection_return_lot_allocations);
    expect(projections.commerce_fulfillment_lines).toBe(sqlByKind.commerce_rd_dedupe_fulfillment_lines);
    expect(projections.commerce_fulfillments).toBe(sqlByKind.commerce_rd_dedupe_fulfillments);
    expect(projections.commerce_returns).toBe(sqlByKind.commerce_rd_dedupe_returns);
    expect(projections.commerce_settings).toBe(sqlByKind.commerce_rd_dedupe_settings);
    expect(projections.commerce_warehouses).toBe(sqlByKind.commerce_rd_dedupe_warehouses);
    expect(Object.isFrozen(projections)).toBe(true);
  });

  it('owns the three attachment policy descriptor reads as native kinds', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, marker] of [
      ['RD_POLICY_PURCHASE_RECEIPT', 'commerce_rd_policy_purchase_receipt', "o.kind='purchase'"],
      ['RD_POLICY_FULFILLMENT', 'commerce_rd_policy_fulfillment', 'NULL::text department_id,o.kind,f.version'],
      ['RD_POLICY_PRODUCT', 'commerce_rd_policy_product', 'NULL::text branch_id,NULL::text department_id,version'],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(marker);
      expect(plans).toContain(`kind: ${kind},`);
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn policy_descriptor_reads_keep_their_exact_literals()');
    const source = await readFile(adapters('attachments-policy-facts.ts'), 'utf8');
    for (const sql of [
      "SELECT o.company_id,o.branch_id,o.department_id,o.version FROM commerce_orders o WHERE o.id=? AND o.company_id=? AND o.kind='purchase'",
      'SELECT o.company_id,o.branch_id,NULL::text department_id,o.kind,f.version FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=?',
      'SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM commerce_products WHERE id=? AND company_id=?',
    ]) expect(source).not.toContain(sql);
    expect(source).toContain("nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>('commerce_rd_policy_purchase_receipt'");
    expect(source).toContain('policyCommerceFacts(db:SqlDatabase,actor:WorkContext)');
    expect(source).toContain('const readActor={userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}');
    expect(source).toContain("('commerce_rd_policy_fulfillment',[facts.targetId,facts.companyId],db,readActor)");
    expect(source).toContain("('commerce_rd_policy_product',[facts.targetId,facts.companyId],db,readActor)");
    expect(source).toContain("('commerce_rd_policy_sales_delivery',[facts.targetId,facts.companyId],db,readActor)");
    expect(source).toContain("('commerce_rd_policy_purchase_order',[facts.targetId,facts.companyId],db,readActor)");
    expect(source).not.toContain('commerceOrdersReadSql');
  });

  it('owns the Commerce posting-prerequisite state witness as a native kind', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_POSTING_PREREQUISITE_STATE: &str = "commerce_rd_posting_prerequisite_state";');
    expect(plans).toContain('kind: RD_POSTING_PREREQUISITE_STATE,');
    expect(plans).toContain('5usize');
    expect(plans).toContain('fn posting_prerequisite_state_keeps_its_exact_literal()');
    // Lane548 P1 cutover round18: bridge const retired; the caller carries the wire literal.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_POSTING_PREREQUISITE_STATE = 'commerce_rd_posting_prerequisite_state';",
    );
    const source = await readFile(adapters('posting-prerequisite-sources.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).toContain("nativeCommerceReadFirst<{configured:boolean;history:boolean}>('commerce_rd_posting_prerequisite_state',[companyId,companyId,companyId,companyId,companyId],database)");
    expect(source).toContain('Commerce initial posting state is unavailable.');
  });

  it('owns all inventory attachment image reads as native kinds', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const [kind, wire, marker, binds] of [
      ['RD_INVENTORY_ATTACHMENT_WAREHOUSES', 'commerce_rd_inventory_attachment_warehouses', 'jsonb_agg(to_jsonb(w) ORDER BY w.id)::text image', 2],
      ['RD_INVENTORY_ATTACHMENT_PRODUCTS', 'commerce_rd_inventory_attachment_products', 'jsonb_agg(to_jsonb(p) ORDER BY p.id)::text image', 2],
      ['RD_INVENTORY_ATTACHMENT_STOCK', 'commerce_rd_inventory_attachment_stock', 'jsonb_agg(to_jsonb(s) ORDER BY s.warehouse_id,s.product_id)::text image', 3],
      ['RD_INVENTORY_ATTACHMENT_RECEIPT', 'commerce_rd_inventory_attachment_receipt', "jsonb_build_object('receipt',to_jsonb(f)", 2],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(marker);
      expect(plans).toContain(`kind: ${kind},`);
      expect(plans).toContain(`${binds}usize`);
      // Lane488 P1 cutover round7: inventory-attachment bridge consts
      // retired; the inventory-attachment-sources call sites carry literals.
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${kind} = '${wire}';`,
      );
    }
    expect(plans).toContain('fn inventory_attachment_images_keep_their_exact_literals()');
    const source = await readFile(adapters('inventory-attachment-sources.ts'), 'utf8');
    expect(source).not.toContain('SELECT ');
    expect(source).toContain("('commerce_rd_inventory_attachment_warehouses',[companyId,JSON.stringify(input.warehouseIds)],database,readActor)");
    expect(source).toContain("('commerce_rd_inventory_attachment_products',[companyId,JSON.stringify(input.productIds)],database,readActor)");
    expect(source).toContain("('commerce_rd_inventory_attachment_stock',[companyId,JSON.stringify(input.warehouseIds),JSON.stringify(input.productIds)],database,readActor)");
    expect(source).toContain("('commerce_rd_inventory_attachment_receipt',[companyId,input.receiptId],database,readActor)");
    expect(source).toContain('COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES');
    expect(source).toContain('nativeCommerceLock(COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES,database)');
  });

  it('owns the workspace order-existence probe as a native kind', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_WORKSPACE_ORDER_EXISTS: &str = "commerce_rd_workspace_order_exists";');
    expect(plans).toContain('"SELECT 1 FROM commerce_orders WHERE id=?"');
    expect(plans).toContain('kind: RD_WORKSPACE_ORDER_EXISTS,');
    expect(plans).toContain('fn workspace_order_exists_keeps_its_exact_literal()');
    // Lane513 P1 cutover round12: workspace-order bridge const retired; the
    // record-purchases call site carries the exact wire literal.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_WORKSPACE_ORDER_EXISTS = 'commerce_rd_workspace_order_exists';",
    );
    const source = await readFile(adapters('record-purchases.ts'), 'utf8');
    expect(source).not.toContain('SELECT 1 FROM commerce_orders WHERE id=?');
    expect(source).not.toContain("nativeCommerceReadFirst<{ '1': number }>('commerce_rd_workspace_order_exists',[id],database)");
    // Family-24: the source-scope text (capability predicates, clock and
    // assignment guard) is Rust-owned; record-purchases only plans it.
    expect(source).not.toContain('assignmentReadSql');
    expect(source).not.toContain('nativeCommercialCapabilityPredicate');
    expect(source).not.toContain('packageClockSql');
    expect(source).not.toContain('EXISTS(WITH commerce_source_clock');
    expect(source).toContain('commerce_rd_source_scope_');
    expect(source).toContain('nativeCommerceReadPlan');
  });

  it('owns the order source-id lookup as a native kind', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    expect(plans).toContain('pub const RD_ORDER_BY_SOURCE_ID: &str = "commerce_rd_order_by_source_id";');
    expect(plans).toContain('"SELECT id,number FROM commerce_orders WHERE source_id=? AND company_id=?"');
    expect(plans).toContain('kind: RD_ORDER_BY_SOURCE_ID,');
    expect(plans).toContain('fn order_by_source_id_keeps_its_exact_literal()');
    // Lane483 P1 cutover round6: order-read bridge consts retired; the
    // commerce-order-read call site carries the exact wire literals.
    expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
      "export const RD_ORDER_BY_SOURCE_ID = 'commerce_rd_order_by_source_id';",
    );
    const source = await readFile(adapters('commerce-order-read.ts'), 'utf8');
    expect(source).not.toContain('SELECT id,number FROM commerce_orders WHERE source_id=? AND company_id=?');
    expect(source).toContain("nativeCommerceReadAll<Row>('commerce_rd_order_by_source_id',[facts.id],db)");
    expect(source).not.toContain('people_payrollProjectionSources');
    expect(source).not.toMatch(/db\.prepare\(/);
    for (const [name, wire] of [['RD_ORDER_READ_HISTORY','commerce_rd_order_read_history'],['RD_ORDER_READ_FULFILLMENT_EVIDENCE','commerce_rd_order_read_fulfillment_evidence'],['RD_ORDER_READ_CUSTOMER_NOTIFICATIONS','commerce_rd_order_read_customer_notifications'],['RD_ORDER_READ_NOTIFICATION_SETTINGS','commerce_rd_order_read_notification_settings']] as const) {
      expect(source).toContain(`'${wire}'`);
      expect(plans).toContain(`pub const ${name}: &str`);
      expect(readFileSync(adapters('native-commerce-read.ts'), 'utf8')).not.toContain(
        `export const ${name} = '${wire}';`,
      );
    }
    expect(plans).toContain('commerce_rd_order_read_history');
    expect(plans).toContain('commerce_rd_order_read_fulfillment_evidence');
    expect(plans).toContain('commerce_rd_order_read_customer_notifications');
    expect(plans).toContain('commerce_rd_order_read_notification_settings');
  });

  it('owns the attachment current-scope reads as native kinds', async () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    const bridge = readFileSync(adapters('native-commerce-read.ts'), 'utf8');
    // Lane483 P1 cutover round6: attachment-scope bridge consts retired; the
    // attachment-read scopeKind ternary carries the exact wire literals.
    for (const [kind, wire] of [['RD_ATTACHMENT_CURRENT_SCOPE_BASE','commerce_rd_attachment_current_scope_base'],['RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY','commerce_rd_attachment_current_scope_authority'],['RD_ATTACHMENT_CURRENT_SCOPE_HR','commerce_rd_attachment_current_scope_hr'],['RD_ATTACHMENT_CURRENT_SCOPE_AUTHORITY_HR','commerce_rd_attachment_current_scope_authority_hr']] as const) {
      expect(plans).toContain(`pub const ${kind}: &str =`);
      expect(plans).toContain(`"${wire}"`);
      expect(plans).toContain(`kind: ${kind},`);
      expect(bridge).not.toContain(`export const ${kind} = '${wire}';`);
    }
    const source = await readFile(adapters('attachment-read.ts'), 'utf8');
    expect(source).toContain("const scopeKind=actor.authority?(actor.iam?.hrAppointmentVersion!==undefined?'commerce_rd_attachment_current_scope_authority_hr':'commerce_rd_attachment_current_scope_authority'):(actor.iam?.hrAppointmentVersion!==undefined?'commerce_rd_attachment_current_scope_hr':'commerce_rd_attachment_current_scope_base')");
    expect(source).not.toContain('RD_ATTACHMENT_CURRENT_SCOPE');
  });
});

/** r30: fixed owner-local Commerce guards move behind native command-plan
 * kinds and the deferred assertion descriptor; no guard SQL stays in TS. */
const nativeGuardCases = [
  ['RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE', 'commerce_rd_guard_warehouse_product_active', "EXISTS(SELECT 1 FROM commerce_warehouses w JOIN commerce_products p ON p.company_id=w.company_id WHERE w.id=? AND p.id=? AND w.company_id=? AND w.status='active' AND p.status='active')"],
  ['RD_GUARD_RETURN_LINE_REMAINING', 'commerce_rd_guard_return_line_remaining', "(SELECT quantity_milli-COALESCE((SELECT SUM(rl.quantity_milli) FROM commerce_return_lines rl JOIN commerce_returns r ON r.id=rl.return_id WHERE rl.fulfillment_line_id=? AND r.status!='rejected'),0)>=? FROM commerce_fulfillment_lines WHERE id=? AND fulfillment_id=?)"],
  ['RD_GUARD_ORDER_LINE_FULFILLABLE', 'commerce_rd_guard_order_line_fulfillable', 'EXISTS(SELECT 1 FROM commerce_order_lines WHERE id=? AND fulfilled_milli=? AND quantity_milli-fulfilled_milli>=?)'],
  ['RD_GUARD_FULFILLMENT_INVOICE_ABSENT', 'commerce_rd_guard_fulfillment_invoice_absent', 'EXISTS(SELECT 1 FROM commerce_fulfillments WHERE id=? AND version=? AND invoice_id IS NULL)'],
  ['RD_GUARD_RETURN_REQUESTED_VERSION', 'commerce_rd_guard_return_requested_version', "EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND status='requested' AND version=?)"],
  ['RD_GUARD_PRODUCT_ACTIVE_VERSION', 'commerce_rd_guard_product_active_version', "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND version=? AND status='active')"],
  ['RD_GUARD_PRODUCT_COMPANY_ACTIVE', 'commerce_rd_guard_product_company_active', "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status='active')"],
  ['RD_GUARD_WAREHOUSE_VERSION_ACTIVE', 'commerce_rd_guard_warehouse_version_active', "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND version=? AND status='active')"],
  ['RD_GUARD_WAREHOUSE_COMPANY_ACTIVE', 'commerce_rd_guard_warehouse_company_active', "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND status='active')"],
  ['RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE', 'commerce_rd_guard_warehouse_branch_version_active', "EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=? AND status='active')"],
  ['RD_GUARD_PRODUCT_COMPANY_VERSION', 'commerce_rd_guard_product_company_version', 'EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND version=?)'],
  ['RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION', 'commerce_rd_guard_warehouse_company_branch_version', 'EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=? AND company_id=? AND branch_id=? AND version=?)'],
  ["RD_GUARD_STOCK_ABSENT", "commerce_rd_guard_stock_absent", "NOT EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?)"],
  ["RD_GUARD_STOCK_VERSION", "commerce_rd_guard_stock_version", "EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=?)"],
  ["RD_GUARD_STOCK_SNAPSHOT", "commerce_rd_guard_stock_snapshot", "EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=? AND quantity_milli=? AND value_minor=?)"],
  ["RD_GUARD_STOCK_ISSUE", "commerce_rd_guard_stock_issue", "EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? AND version=? AND quantity_milli>=? AND value_minor>=?)"],
  ["RD_GUARD_STOCK_RESERVE_AVAILABILITY", "commerce_rd_guard_stock_reserve_availability", "COALESCE((SELECT quantity_milli FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?),0)-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?),0)>=?"],
  ["RD_GUARD_STOCK_WAREHOUSE_EMPTY", "commerce_rd_guard_stock_warehouse_empty", "NOT EXISTS(SELECT 1 FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND quantity_milli>0)"],
  ["RD_GUARD_REFUND_CASH_ACCOUNT", "commerce_rd_guard_refund_cash_account", "EXISTS(SELECT 1 FROM (SELECT \"id\",\"chart_id\",\"company_id\",\"code\",\"name\",\"category\",\"parent_id\",\"currency\",\"is_control\",\"status\",\"version\",\"created_at\",\"updated_at\",\"control_kind\" FROM finance_accounts) finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category='asset' AND status='active' AND id<>? AND (id=(SELECT cash_account_id FROM commerce_settings WHERE company_id=finance_accounts.company_id) OR (?::text IS NOT NULL AND control_kind='bank')))"],
  ["RD_GUARD_REFUND_FOREIGN_CREDIT", "commerce_rd_guard_refund_foreign_credit", "EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"return_id\",\"invoice_id\",\"party_id\",\"direction\",\"currency\",\"chart_id\",\"balance_account_id\",\"amount_minor\",\"outstanding_minor\",\"status\",\"beneficiary_name\",\"beneficiary_account\",\"approval_reason\",\"created_by\",\"approved_by\",\"approved_at\",\"version\",\"created_at\",\"updated_at\",\"base_amount_minor\",\"base_outstanding_minor\",\"source_credit_journal_id\",\"billing_correction_id\" FROM finance_refund_obligations) o JOIN commerce_returns r ON r.id=o.return_id JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=o.source_credit_journal_id AND j.id=r.credit_journal_id AND j.company_id=o.company_id AND j.chart_id=o.chart_id WHERE o.id=? AND o.base_outstanding_minor=? AND j.status IN ('posted','reversed'))"],
] as const;

describe('Commerce guards and probes are native command-plan kinds', () => {
  const source = (file: string) => readFileSync(adapters(file), 'utf8');

  it('registers every exact guard literal in Rust and the TS bridge', () => {
    const plans = source('native_commerce_read_sql.rs');
    const bridge = source('native-commerce-read.ts');
    // Lane455 P1 cutover: these TS bridge consts are retired; their exact
    // wire literals now live at the commerce/production call sites instead.
    // Lane462 round-2 cutover: the product/warehouse version guards retired
    // here too; their literals live at the counts/transfers call sites.
    // Lane472 P1 cutover round4: the refund cash/foreign-credit guards
    // retired here too; their literals live at the finance-refund call site.
    // Lane479 P1 cutover round5: the stock absent/snapshot guards retired
    // here too; their literals live at the inventory-transit call site.
    // Lane731 P1 cutover: RD_GUARD_STOCK_VERSION bridge const retired too;
    // its literals live at the inventory-consumption/transit call sites.
    const retiredBridgeGuards = new Set([
      'RD_GUARD_WAREHOUSE_PRODUCT_ACTIVE',
      'RD_GUARD_RETURN_LINE_REMAINING',
      'RD_GUARD_ORDER_LINE_FULFILLABLE',
      'RD_GUARD_FULFILLMENT_INVOICE_ABSENT',
      'RD_GUARD_RETURN_REQUESTED_VERSION',
      'RD_GUARD_PRODUCT_COMPANY_ACTIVE',
      'RD_GUARD_PRODUCT_COMPANY_VERSION',
      'RD_GUARD_WAREHOUSE_COMPANY_BRANCH_VERSION',
      'RD_GUARD_STOCK_ISSUE',
      'RD_GUARD_STOCK_RESERVE_AVAILABILITY',
      'RD_GUARD_STOCK_WAREHOUSE_EMPTY',
      'RD_GUARD_PRODUCT_ACTIVE_VERSION',
      'RD_GUARD_WAREHOUSE_VERSION_ACTIVE',
      'RD_GUARD_WAREHOUSE_COMPANY_ACTIVE',
      'RD_GUARD_WAREHOUSE_BRANCH_VERSION_ACTIVE',
      'RD_GUARD_REFUND_CASH_ACCOUNT',
      'RD_GUARD_REFUND_FOREIGN_CREDIT',
      'RD_GUARD_STOCK_ABSENT',
      'RD_GUARD_STOCK_SNAPSHOT',
      'RD_GUARD_STOCK_VERSION',
    ]);
    const literalConsumers = `${source('commerce.ts')}\n${source('production-command-sources.ts')}\n${source('inventory-counts-sources.ts')}\n${source('inventory-transfers-sources.ts')}\n${source('finance-refund-source.ts')}\n${source('inventory-transit-sources.ts')}\n${source('inventory-consumption-sources.ts')}`;
    for (const [kind, wire, sql] of nativeGuardCases) {
      expect(plans).toContain(`pub const ${kind}: &str =`);
      expect(plans).toContain(`"${wire}"`);
      expect(plans).toContain(`"${sql.replaceAll('\\', '\\\\').replaceAll('"', '\\"').replaceAll('\n', '\\n')}"`);
      expect(plans).toContain(`kind: ${kind},`);
      if (retiredBridgeGuards.has(kind)) expect(literalConsumers, kind).toContain(`'${wire}'`);
      else expect(bridge).toContain(`export const ${kind} = '${wire}';`);
    }
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(plans).not.toContain('assert_eq!(STATEMENTS.len(), 83);');
    expect(bridge).toContain('export function nativeCommerceGuard(');
    expect(bridge).toContain('assertionPlan(context?.db ?? db, context?.key ?? key, step, { sql: statement.sql, values: statement.values })');
  });

  it('owns the billing-correction open-return probe as a native read kind', () => {
    const plans = source('native_commerce_read_sql.rs');
    const bridge = source('native-commerce-read.ts');
    const sql = "SELECT 1 FROM commerce_returns WHERE invoice_id=? AND status IN ('requested','approved','posted')";
    expect(plans).toContain('pub const RD_BILLING_CORRECTION_EXTERNAL_CREDIT: &str =');
    expect(plans).toContain('"commerce_rd_billing_correction_external_credit"');
    expect(plans).toContain(`"${sql}"`);
    expect(plans).toContain('kind: RD_BILLING_CORRECTION_EXTERNAL_CREDIT,');
    // Lane472 P1 cutover round4: bridge const retired; finance-refund-source
    // carries the exact wire literal at the call site now.
    expect(bridge).not.toContain(
      "export const RD_BILLING_CORRECTION_EXTERNAL_CREDIT = 'commerce_rd_billing_correction_external_credit';",
    );
    const refund = source('finance-refund-source.ts');
    expect(refund).not.toContain(sql);
    expect(refund).toContain(
      "nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_billing_correction_external_credit', [invoiceId], db)",
    );
  });

  it('rewires every caller to the native guard and deletes the TS literals', () => {
    const commerce = source('commerce.ts');
    for (const kind of [
      "'commerce_rd_guard_warehouse_product_active'",
      "'commerce_rd_guard_return_line_remaining'",
      "'commerce_rd_guard_order_line_fulfillable'",
      "'commerce_rd_guard_fulfillment_invoice_absent'",
      "'commerce_rd_guard_return_requested_version'",
      "'commerce_rd_guard_product_active_version'",
      "'commerce_rd_guard_product_company_version'",
      "'commerce_rd_guard_warehouse_company_branch_version'",
    ]) {
      expect(commerce).toContain(`nativeCommerceGuard(db, facts.key, facts.guardId, ${kind}`);
    }
    const counts = source('inventory-counts-sources.ts');
    for (const kind of [
      "'commerce_rd_guard_product_active_version'",
      "'commerce_rd_guard_warehouse_version_active'",
      "'commerce_rd_guard_warehouse_company_active'",
    ]) {
      expect(counts).toContain(`nativeCommerceGuard(db, key, value, ${kind}`);
    }
    const transfers = source('inventory-transfers-sources.ts');
    for (const kind of ["'commerce_rd_guard_warehouse_branch_version_active'", "'commerce_rd_guard_product_active_version'"]) {
      expect(transfers).toContain(`nativeCommerceGuard(db, key, value, ${kind}`);
    }
    const production = source('production-command-sources.ts');
    expect(production.split("nativeCommerceGuard(db, key, value, 'commerce_rd_guard_product_company_active'").length - 1).toBe(2);

    for (const text of [commerce, counts, transfers, production]) {
      expect(text).not.toContain('EXISTS(SELECT 1 FROM commerce_warehouses');
      expect(text).not.toContain('EXISTS(SELECT 1 FROM commerce_products');
      expect(text).not.toContain('EXISTS(SELECT 1 FROM commerce_order_lines');
      expect(text).not.toContain('EXISTS(SELECT 1 FROM commerce_fulfillments');
      expect(text).not.toContain('EXISTS(SELECT 1 FROM commerce_returns');
    }
    const shared = source('guarded-source-dedupe-sql.ts');
    expect(shared).not.toContain('COMMERCE_PRODUCT_ACTIVE_VERSION_GUARD_SQL');
    expect(shared).not.toContain('COMMERCE_RETURN_REQUESTED_VERSION_GUARD_SQL');
    // The company-active guard is owned byte-for-byte by its mounted native
    // kind; the shared TS file no longer carries the retired constant.
    expect(shared.split('COMMERCE_PRODUCT_COMPANY_ACTIVE_GUARD_SQL').length - 1).toBe(0);
    const plans = source('native_commerce_read_sql.rs');
    expect(plans).toContain('pub const RD_GUARD_PRODUCT_COMPANY_ACTIVE: &str = "commerce_rd_guard_product_company_active";');
    expect(plans).toContain('"EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND company_id=? AND status=\'active\')"');
    expect(plans).toContain('kind: RD_GUARD_PRODUCT_COMPANY_ACTIVE,');
    expect(source('production-command-sources.ts')).toContain("'commerce_rd_guard_product_company_active'");
  });

  it('keeps cross-owner projections but moves fixed stock locks and rowsets native', () => {
    expect(source('commerce.ts')).toContain('COMMERCE_LOCK_RETURN_UPDATE');
    expect(source('commerce.ts')).toContain("'commerce_rd_stock_by_warehouse_product'");
    expect(source('commerce.ts')).not.toContain('COMMERCE_STOCK_VERSION_GUARD_SQL');
    expect(source('inventory-counts-sources.ts')).toContain("'commerce_rd_count_stock_options'");
    expect(source('inventory-counts-sources.ts')).toContain("'commerce_rd_stock_by_warehouse_product'");
    expect(source('inventory-transfers-sources.ts')).toContain("'commerce_rd_transfer_stock_available'");
    expect(source('inventory-transfers-sources.ts')).toContain("'commerce_rd_stock_by_warehouse_product'");
    expect(source('production-command-sources.ts')).toContain("'commerce_rd_production_stock_available'");
    expect(source('production-command-sources.ts')).toContain('COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE');
  });

  it('owns the refund and flow probes as native read kinds', () => {
    const plans = source('native_commerce_read_sql.rs');
    const bridge = source('native-commerce-read.ts');
    for (const [kind, wire, sql] of [
      ['RD_SERVICE_REFUND_CASH_OWNER_SHAPE', 'commerce_rd_service_refund_cash_owner_shape', "SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"return_id\",\"invoice_id\",\"party_id\",\"direction\",\"currency\",\"chart_id\",\"balance_account_id\",\"amount_minor\",\"outstanding_minor\",\"status\",\"beneficiary_name\",\"beneficiary_account\",\"approval_reason\",\"created_by\",\"approved_by\",\"approved_at\",\"version\",\"created_at\",\"updated_at\",\"base_amount_minor\",\"base_outstanding_minor\",\"source_credit_journal_id\",\"billing_correction_id\" FROM finance_refund_obligations) refund\n JOIN commerce_returns returned ON returned.id=refund.return_id AND returned.company_id=refund.company_id\n JOIN commerce_orders sale ON sale.id=returned.order_id AND sale.company_id=refund.company_id AND sale.kind='sales'\n JOIN commerce_fulfillments fulfilled ON fulfilled.id=returned.fulfillment_id AND fulfilled.order_id=sale.id\n WHERE refund.id=? AND refund.company_id=? AND refund.billing_correction_id IS NULL AND refund.direction='outgoing' AND refund.branch_id IS NULL AND refund.department_id IS NULL\n AND returned.kind='customer_return' AND returned.branch_id IS NULL AND sale.branch_id IS NULL AND sale.department_id IS NULL AND sale.warehouse_id IS NULL AND fulfilled.completion_kind='service' AND fulfilled.journal_id IS NULL\n AND NOT EXISTS(SELECT 1 FROM commerce_settings configured WHERE configured.company_id=refund.company_id)"],
      ['RD_FLOW_DEFINITIONS_READY', 'commerce_rd_flow_definitions_ready', "SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.order_id=? AND o.company_id=? AND f.invoice_id IS NULL AND (NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts) br WHERE br.fulfillment_id=f.id AND br.active=TRUE) OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts) br JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"fulfillment_id\",\"supplier_id\",\"currency\",\"chart_id\",\"clearing_account_id\",\"payable_account_id\",\"tax_account_id\",\"reference\",\"invoice_date\",\"due_date\",\"evidence\",\"expected_subtotal_minor\",\"subtotal_minor\",\"tax_minor\",\"quantity_matches\",\"variance_account_id\",\"reviewed_by\",\"review_reason\",\"invoice_id\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM procurement_bill_matches) m ON m.id=br.match_id WHERE br.fulfillment_id=f.id AND br.active=TRUE AND m.status='approved')) LIMIT 1"],
      ['RD_FLOW_DEFINITIONS_STOCK_GL', 'commerce_rd_flow_definitions_stock_gl', "SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id WHERE f.order_id=? AND o.company_id=? AND j.status IN ('draft','in_review') LIMIT 1"],
      ['RD_FLOW_PARENT', 'commerce_rd_flow_parent', "SELECT f.order_id FROM commerce_fulfillments f JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=f.journal_id WHERE j.id=? AND j.company_id=?"],
    ] as const) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql.replaceAll('\\', '\\\\').replaceAll('"', '\\"').replaceAll('\n', '\\n')}"`);
      expect(plans).toContain(`kind: ${kind},`);
      // Lane472 P1 cutover round4: all four bridge consts retired; the
      // workflow/finance-refund call sites carry the exact wire literals.
      expect(bridge).not.toContain(`export const ${kind} = '${wire}';`);
    }
    expect(source('workflow-flow-routing-facts.ts')).toContain("'commerce_rd_flow_parent'");
    expect(source('finance-refund-source.ts')).toContain("'commerce_rd_service_refund_cash_owner_shape'");
    // Lane472 P1 cutover round4: the remaining retired bridge consts of this
    // round stay deleted; their call sites carry the exact wire literals.
    for (const retired of [
      'RD_SERVICE_REFUND_CASH_ACCOUNTS',
      'RD_REFUND_CASH_ACCOUNTS',
      'RD_SERVICE_REFUND_CASH_SOURCE',
      'RD_GUARD_SERVICE_REFUND_CASH_SOURCE',
      'RD_FLOW_SERVICE_ORDER',
      'RD_POSTING_SETUP_PRODUCT_ENTRY',
      'RD_POSTING_SETUP_PRODUCT_ENTRY_SCHEDULED',
      'RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT',
      'RD_POSTING_SETUP_PRODUCT_ENTRY_ENG',
    ]) {
      expect(bridge, retired).not.toContain(`export const ${retired} = 'commerce_rd_`);
    }
    for (const wire of [
      'commerce_rd_service_refund_cash_accounts',
      'commerce_rd_refund_cash_accounts',
      'commerce_rd_service_refund_cash_source',
      'commerce_rd_guard_service_refund_cash_source',
    ]) {
      expect(source('finance-refund-source.ts'), wire).toContain(`'${wire}'`);
    }
    expect(source('workflow-flow-routing-facts.ts')).toContain("'commerce_rd_flow_service_order'");
    for (const wire of [
      'commerce_rd_posting_setup_product_entry',
      'commerce_rd_posting_setup_product_entry_scheduled',
      'commerce_rd_posting_setup_product_entry_built',
      'commerce_rd_posting_setup_product_entry_eng',
    ]) {
      expect(source('posting-setup.ts'), wire).toContain(`'${wire}'`);
    }
  });
});

/** r32: fixed owner-local order/return/Sales-service source witnesses move
 * behind native command-plan reads and guards; every exact literal, bind order
 * and transaction shape stays byte-identical. */
const nativeSourceCases = [
  ['RD_ORDER_ATTACHMENT_PURCHASE', 'commerce_rd_order_attachment_purchase', "SELECT company_id,branch_id,department_id,version,state FROM commerce_orders WHERE id=? AND company_id=? AND kind='purchase'", 2],
  ['RD_ORDER_ATTACHMENT_QUOTE_SALES', 'commerce_rd_order_attachment_quote_sales', "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind IN ('quote','sales')", 2],
  ['RD_POLICY_SALES_DELIVERY', 'commerce_rd_policy_sales_delivery', "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind='sales'", 2],
  ['RD_POLICY_PURCHASE_ORDER', 'commerce_rd_policy_purchase_order', "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=? AND company_id=? AND kind='purchase'", 2],
  ['RD_FULFILLMENT_CURRENT', 'commerce_rd_fulfillment_current', 'SELECT 1 FROM commerce_fulfillments WHERE id=? AND order_id=? AND version=?', 3],
  ['RD_RETURN_STOCK_LINES', 'commerce_rd_return_stock_lines', "SELECT 1 FROM commerce_return_lines r JOIN commerce_fulfillment_lines f ON f.id=r.fulfillment_line_id JOIN commerce_order_lines l ON l.id=f.order_line_id WHERE r.return_id=? AND l.item_type!='service' LIMIT 1", 1],
  ['RD_RETURN_VERSION_BY_COMPANY', 'commerce_rd_return_version_by_company', 'SELECT version FROM commerce_returns WHERE id=? AND company_id=?', 2],
  ['RD_ORDER_STATE_VERSION', 'commerce_rd_order_state_version', 'SELECT state,version FROM commerce_orders WHERE company_id=? AND id=?', 2],
  ['RD_PRODUCT_SOURCE_IMAGE', 'commerce_rd_product_source_image', 'SELECT to_jsonb(p)::text source FROM commerce_products p WHERE id=? AND company_id=?', 2],
  ['RD_PRODUCT_CREATE_RECEIPT', 'commerce_rd_product_create_receipt', "SELECT to_jsonb(r)::text source FROM command_receipts r WHERE command_id=? AND operation='commerce.products.create' AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?", 4],
  ['RD_SERVICE_PRODUCTS', 'commerce_rd_service_products', "SELECT id,sku,name,unit,price_minor, tax_bps,status,version FROM commerce_products WHERE company_id=? AND item_type='service' AND tracking_mode='none' ORDER BY sku,id", 1],
  ['RD_GUARD_FULFILLMENT_ORDER_VERSION', 'commerce_rd_guard_fulfillment_order_version', 'EXISTS(SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.id=? AND o.company_id=? AND f.version=?)', 3],
  ['RD_GUARD_ORDER_CONFIRMED_VERSION', 'commerce_rd_guard_order_confirmed_version', "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND state IN ('confirmed','partially_fulfilled'))", 3],
  ['RD_GUARD_SALES_SOURCE_ORDER', 'commerce_rd_guard_sales_source_order', "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND source_id=? AND kind='sales')", 3],
  ['RD_GUARD_RETURN_CREDIT_CAPACITY', 'commerce_rd_guard_return_credit_capacity', "COALESCE((SELECT SUM(r.total_minor) FROM commerce_returns r WHERE r.invoice_id=? AND r.id<>? AND r.status IN ('approved','posted')),0)=?", 3],
  ['RD_GUARD_RETURN_VERSION', 'commerce_rd_guard_return_version', 'EXISTS(SELECT 1 FROM commerce_returns WHERE id=? AND company_id=? AND version=?)', 3],
] as const;

describe('Commerce r32 source witnesses are native command-plan kinds', () => {
  const source = (file: string) => readFileSync(adapters(file), 'utf8');

  it('registers every exact literal and bind count in Rust and the TS bridge', () => {
    const plans = source('native_commerce_read_sql.rs');
    const bridge = source('native-commerce-read.ts');
    for (const [kind, wire, sql, binds] of nativeSourceCases) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`"${sql}"`);
      expect(plans).toContain(`kind: ${kind},`);
      expect(plans).toContain(`${binds}usize`);
      // Lane488 P1 cutover round7: RD_FULFILLMENT_CURRENT bridge const retired.
      // Lane506 P1 cutover round10: RD_PRODUCT_SOURCE_IMAGE, RD_PRODUCT_CREATE_RECEIPT and RD_SERVICE_PRODUCTS bridge consts retired.
      // Lane513 P1 cutover round12: RD_ORDER_ATTACHMENT_PURCHASE, RD_ORDER_ATTACHMENT_QUOTE_SALES and RD_GUARD_RETURN_CREDIT_CAPACITY bridge consts retired.
      // Lane520 P1 cutover round13: RD_RETURN_VERSION_BY_COMPANY and RD_GUARD_RETURN_VERSION bridge consts retired.
      // Lane537 P1 cutover round16: RD_ORDER_STATE_VERSION bridge const retired.
      // Lane548 P1 cutover round18: RD_GUARD_ORDER_CONFIRMED_VERSION bridge const retired.
      if (!['RD_POLICY_SALES_DELIVERY', 'RD_POLICY_PURCHASE_ORDER', 'RD_RETURN_STOCK_LINES', 'RD_GUARD_FULFILLMENT_ORDER_VERSION', 'RD_GUARD_SALES_SOURCE_ORDER', 'RD_FULFILLMENT_CURRENT', 'RD_PRODUCT_SOURCE_IMAGE', 'RD_PRODUCT_CREATE_RECEIPT', 'RD_SERVICE_PRODUCTS', 'RD_ORDER_ATTACHMENT_PURCHASE', 'RD_ORDER_ATTACHMENT_QUOTE_SALES', 'RD_GUARD_RETURN_CREDIT_CAPACITY', 'RD_RETURN_VERSION_BY_COMPANY', 'RD_GUARD_RETURN_VERSION', 'RD_ORDER_STATE_VERSION', 'RD_GUARD_ORDER_CONFIRMED_VERSION'].includes(kind)) expect(bridge).toContain(`export const ${kind} = '${wire}';`);
      else expect(bridge).not.toContain(`export const ${kind} = '${wire}';`);
    }
    expect(plans).toContain('fn order_attachment_return_and_service_sources_keep_their_exact_literals()');
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
  });

  it('rewires every caller and deletes the owner SQL literal', () => {
    const af = source('attachments-operational-facts.ts');
    expect(af).toContain("nativeCommerceReadFirst<TargetRow & { state: string }>('commerce_rd_order_attachment_purchase',[facts.targetId,facts.companyId],db)");
    expect(af).toContain("nativeCommerceReadFirst<TargetRow>('commerce_rd_order_attachment_quote_sales',[facts.targetId,facts.companyId],db)");
    expect(af).not.toContain('commerceOrdersReadSql');

    const ap = source('attachments-policy-facts.ts');
    expect(ap).toContain("('commerce_rd_policy_sales_delivery',[facts.targetId,facts.companyId],db,readActor)");
    expect(ap).toContain("('commerce_rd_policy_purchase_order',[facts.targetId,facts.companyId],db,readActor)");
    expect(ap).not.toContain('commerceOrdersReadSql');

    expect(source('attachments-service-facts.ts')).toContain(
      "'commerce_rd_guard_fulfillment_order_version',[targetId,companyId,version]",
    );
    expect(source('ecommerce-sources.ts')).toContain(
      "nativeCommerceReadFirst<unknown>('commerce_rd_fulfillment_current', [id, orderId, version], db)",
    );
    expect(source('planning-resource-sources.ts')).toContain(
      "nativeCommerceGuard(db, key, value, 'commerce_rd_guard_order_confirmed_version', [id, companyId, version])",
    );
    expect(source('purchase-boundary.ts')).toContain(
      "nativeCommerceReadFirst<unknown>('commerce_rd_return_stock_lines',[command.target.id],database)",
    );
    expect(source('purchase-boundary.ts')).toContain(
      'nativeCommerceGuard(database,key,"commerce-conversion-source",\'commerce_rd_guard_sales_source_order\'',
    );
    expect(source('commerce-return-accounting.ts')).toContain(
      "nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_return_credit_capacity', facts.values)",
    );
    expect(source('finance-tax-source-version.ts')).toContain(
      "nativeCommerceReadFirst<{version:number}>('commerce_rd_return_version_by_company',[id,companyId],db)",
    );
    expect(source('finance-tax-source-version.ts')).toContain(
      "nativeCommerceGuard(db,key,label,'commerce_rd_guard_return_version',[id,companyId,version])",
    );
    expect(source('workflow-purchases.ts')).toContain(
      "nativeCommerceReadFirst<{state:string;version:number}>('commerce_rd_order_state_version',[actor.companyId,id],database)",
    );
    expect(source('workflow-purchases.ts')).not.toContain('RD_ORDER_STATE_VERSION');
    const sales = source('sales-service-products.ts');
    expect(sales).toContain("nativeCommerceReadFirst<string>('commerce_rd_product_source_image',[id,actor.companyId],database)");
    expect(sales).toContain("nativeCommerceReadFirst<string>('commerce_rd_product_create_receipt',[key,id,actor.userId,actor.companyId],database)");
    expect(sales).toContain("nativeCommerceReadAll<{id:string;sku:string;name:string;unit:string;price_minor:number;tax_bps:number;status:'active'|'archived';version:number}>('commerce_rd_service_products',[actor.companyId],database)");
    for (const [kind, , sql] of nativeSourceCases) {
      for (const file of ['attachments-operational-facts.ts','attachments-policy-facts.ts','attachments-service-facts.ts','ecommerce-sources.ts','planning-resource-sources.ts','purchase-boundary.ts','commerce-return-accounting.ts','finance-tax-source-version.ts','sales-service-products.ts']) {
        expect(source(file), `${kind} literal in ${file}`).not.toContain(sql);
      }
    }
    // The workflow read is gone; only its retained FOR SHARE lock contains the
    // same column list.
    expect(source('workflow-purchases.ts')).not.toContain(
      'database.prepare("SELECT state,version FROM commerce_orders WHERE company_id=? AND id=?")',
    );
  });

  it('moves fixed caller locks native and leaves true dynamic projections', () => {
    expect(source('workflow-purchases.ts')).toContain('COMMERCE_LOCK_ORDER_STATE_SHARE');
    expect(source('planning-resource-sources.ts')).toContain('COMMERCE_LOCK_ORDER_SOURCE_SHARE');
    expect(source('commerce-goods-accounting.ts')).toContain('COMMERCE_LOCK_FULFILLMENT_UPDATE');
    expect(source('finance-refund-source.ts')).not.toContain('financeProjectionSources');
    expect(source('inventory-counts-sources.ts')).toContain("'commerce_rd_count_stock_options'");
    expect(source('production-command-sources.ts')).toContain('COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE');
    expect(source('inventory-transfers-sources.ts')).toContain("'commerce_rd_transfer_stock_available'");
    expect(source('workflow-flow-routing-facts.ts')).toContain("'commerce_rd_work_fulfillments_rows'");
    expect(source('purchase-boundary.ts')).toContain("'commerce_rd_purchase_stock_lines'");
    expect(source('records-source-facts.ts')).toContain("'commerce_rd_record_source_order'");
    expect(source('records-source-facts.ts')).toContain("'commerce_rd_guard_record_source_order'");
    expect(source('records-source-facts.ts')).not.toContain('RD_RECORD_SOURCE_ORDER');
    expect(source('manufacturing-accounting-sources.ts')).toContain("'commerce_rd_guard_mfg_inventory_mapping'");
    expect(source('manufacturing-accounting-sources.ts')).toContain("'commerce_rd_guard_mfg_functional_currency'");
    expect(source('manufacturing-accounting-sources.ts')).not.toContain('RD_GUARD_MFG_INVENTORY_MAPPING');
    // Lane520 P1 cutover round13: RD_RECORD_SOURCE_ORDER, RD_GUARD_RECORD_SOURCE_ORDER, RD_GUARD_MFG_INVENTORY_MAPPING and RD_GUARD_MFG_FUNCTIONAL_CURRENCY bridge consts retired.
    for (const retired of ['RD_RECORD_SOURCE_ORDER', 'RD_GUARD_RECORD_SOURCE_ORDER', 'RD_GUARD_MFG_INVENTORY_MAPPING', 'RD_GUARD_MFG_FUNCTIONAL_CURRENCY']) {
      expect(source('native-commerce-read.ts'), retired).not.toContain(`export const ${retired} =`);
    }
    // Lane559 P1 cutover round19: RD_QUALITY_ORIGIN_ROW, RD_LANDED_COST_RECEIPT and RD_POS_INITIAL_STOCK_SOURCE bridge consts retired; sole consumers carry the literals.
    // retire.commerce.next-read-family-4: the landed-cost receipt-source fragment is planned from commerce_rd_landed_cost_receipt_sources; no SQL template remains in TS.
    expect(source('quality-purchase-sources.ts')).toContain("'commerce_rd_quality_origin_row'");
    expect(source('quality-purchase-sources.ts')).not.toContain('RD_QUALITY_ORIGIN_ROW');
    expect(source('landed-cost-purchase-sources.ts')).toContain("'commerce_rd_landed_cost_receipt_sources'");
    expect(source('landed-cost-purchase-sources.ts')).toContain('commerceLandedCostReceiptSourcesAsync');
    expect(source('landed-cost-purchase-sources.ts')).not.toContain('RD_LANDED_COST_RECEIPT_SOURCES');
    expect(source('landed-cost-purchase-sources.ts')).not.toContain("o.kind='purchase' JOIN commerce_warehouses");
    // retire.commerce.next-read-family-27: the CRM order-source and quality
    // origin-rows fragments are planned from their native kinds; the sync
    // SQL consts are retired (consumers use the Async shells).
    expect(source('crm-purchase-sources.ts')).toContain("'commerce_rd_crm_order_sources'");
    expect(source('crm-purchase-sources.ts')).toContain('crmCommerceOrderSourcesAsync');
    expect(source('crm-purchase-sources.ts')).not.toContain('RD_CRM_ORDER_SOURCES');
    expect(source('crm-purchase-sources.ts')).not.toContain('SELECT ');
    expect(source('quality-purchase-sources.ts')).toContain("'commerce_rd_quality_origin_rows'");
    expect(source('quality-purchase-sources.ts')).toContain('commerceQualityOriginRowsAsync');
    expect(source('quality-purchase-sources.ts')).not.toContain('RD_QUALITY_ORIGIN_ROWS');
    expect(source('quality-purchase-sources.ts')).not.toContain('SELECT ');
    expect(source('owner-source-locks.ts')).not.toContain('SELECT ');
    expect(source('pos-initial-physical-stock-sources.ts')).toContain("'commerce_rd_pos_initial_stock_source'");
    expect(source('pos-initial-physical-stock-sources.ts')).not.toContain('RD_POS_INITIAL_STOCK_SOURCE');
    for (const retired of ['RD_QUALITY_ORIGIN_ROW', 'RD_LANDED_COST_RECEIPT', 'RD_POS_INITIAL_STOCK_SOURCE']) {
      expect(source('native-commerce-read.ts'), retired).not.toContain(`export const ${retired} =`);
    }
    expect(source('attachment-purchases.ts')).toContain("'commerce_rd_attachment_witness_order'");
  });
});

describe('native Commerce lock-plan contract', () => {
  const lockJson = readFileSync(adapters('commerce-lock-plans.json'), 'utf8');
  const lockPlans = JSON.parse(lockJson) as Record<string, string>;

  it('is a closed owner contract with the Rust-bound digest', () => {
    expect(Object.keys(lockPlans)).toHaveLength(48);
    expect(createHash('sha256').update(lockJson).digest('hex')).toBe(
      '2fec45fac606f306ec762c9433d443effaafcdcaf0d1e937ade0c5e0f7038393',
    );
    expect(readFileSync(adapters('native_commerce_lock_sql.rs'), 'utf8')).toContain(
      'pub const COMMERCE_LOCK_PLANS_JSON: &str = include_str!("commerce-lock-plans.json");',
    );
    for (const [kind, sql] of Object.entries(lockPlans)) {
      expect(kind, kind).toMatch(/^commerce_lock_[a-z0-9_]{1,100}$/);
      expect(
        sql.startsWith('LOCK TABLE ') ||
          (sql.startsWith('SELECT ') &&
            (sql.endsWith(' FOR UPDATE') || sql.endsWith(' FOR SHARE'))),
        kind,
      ).toBe(true);
      expect(sql, kind).not.toMatch(/;|INSERT |DELETE |UPDATE /);
      if (sql.startsWith('LOCK TABLE ')) expect(sql, kind).not.toContain('?');
    }
  });

  it('keeps the retired fixed statements byte-exact', () => {
    expect(lockPlans[COMMERCE_LOCK_ORDERS_WRITER]).toBe(
      'LOCK TABLE commerce_orders IN SHARE ROW EXCLUSIVE MODE',
    );
    expect(lockPlans[COMMERCE_LOCK_OWNER_SOURCES]).toBe(
      'LOCK TABLE commerce_orders,commerce_order_lines,commerce_fulfillments,commerce_fulfillment_lines,commerce_fulfillment_evidence,commerce_returns,commerce_return_lines,commerce_return_lot_allocations,commerce_return_stock_moves,commerce_goods_valuations,commerce_invoice_goods_carrying,commerce_stock,commerce_stock_moves IN SHARE ROW EXCLUSIVE MODE',
    );
    expect(lockPlans[COMMERCE_LOCK_SERVICE_REFUND_SOURCES]).toBe(
      'LOCK TABLE commerce_settings,commerce_order_lines,commerce_fulfillment_lines IN SHARE MODE',
    );
    expect(lockPlans[COMMERCE_LOCK_RETURN_UPDATE]).toBe(
      'SELECT id FROM commerce_returns WHERE id=? FOR UPDATE',
    );
    expect(lockPlans[COMMERCE_LOCK_STOCK_PRODUCT_UPDATE]).toBe(
      'SELECT product_id FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=? FOR UPDATE',
    );
  });

  it('has one TypeScript kind constant per owner contract key', () => {
    const bridge = readFileSync(adapters('native-commerce-lock.ts'), 'utf8');
    const declared = [...bridge.matchAll(/export const COMMERCE_LOCK_[A-Z0-9_]+ = "([a-z0-9_]+)"/g)]
      .map(match => match[1])
      .sort();
    expect(declared).toEqual(Object.keys(lockPlans).sort());
    expect(new Set(declared).size).toBe(declared.length);
  });

  it('prepares the exact statement and positional binds synchronously', () => {
    const calls: Call[] = [];
    const db = database(calls);
    nativeCommerceLock(COMMERCE_LOCK_RETURN_UPDATE, db, ['return-1']);
    expect(calls).toEqual([
      { sql: 'SELECT id FROM commerce_returns WHERE id=? FOR UPDATE', values: ['return-1'], first: false },
    ]);
    const batch = nativeCommerceLockContract(COMMERCE_LOCK_ORDERS_WRITER, db);
    expect(batch).toHaveLength(1);
    expect(calls[1]).toEqual({
      sql: 'LOCK TABLE commerce_orders IN SHARE ROW EXCLUSIVE MODE',
      values: [],
      first: false,
    });
  });

  it('fails closed on unknown kinds and wrong bind counts', () => {
    const db = database([]);
    expect(() => nativeCommerceLock('SELECT 1', db)).toThrowError(/native Commerce lock plan is unavailable/);
    expect(() => nativeCommerceLock('commerce_lock_unknown', db)).toThrowError(
      /native Commerce lock plan is unavailable/,
    );
    expect(() => nativeCommerceLock(COMMERCE_LOCK_RETURN_UPDATE, db, [])).toThrowError(
      /native Commerce lock plan is unavailable/,
    );
    expect(() => nativeCommerceLock(COMMERCE_LOCK_ORDERS_WRITER, db, ['company-1'])).toThrowError(
      /native Commerce lock plan is unavailable/,
    );
  });

  it('mounts the owner lock-plan route beside the command-plan resolver', () => {
    const http = readFileSync(adapters('order_http.rs'), 'utf8');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/lock-plan",\n            post(lock_plan_handler),',
    );
    expect(http).toContain('native_commerce_lock_sql::lock_plan(kind)');
    expect(http).toContain('native_commerce_lock_sql::lock_plan_bind_count(kind)');
  });

  it('has no dynamic row-lock SQL left in the TypeScript tail', () => {
    for (const file of ['attachment-purchases.ts', 'records-source-facts.ts']) {
      const text = readFileSync(adapters(file), 'utf8');
      expect(text).not.toMatch(/FOR (?:UPDATE|SHARE)/);
    }
    expect(readFileSync(adapters('attachment-purchases.ts'), 'utf8')).toContain('COMMERCE_LOCK_FULFILLMENT_SHARE');
    expect(readFileSync(adapters('records-source-facts.ts'), 'utf8')).toContain('COMMERCE_LOCK_ORDER_SHARE');
  });
});

/** retire.commerce.hospitality-setup-facts: the four retired TS renders
 * (hospitality-setup commerce/products/stock + POS-core register-catalog
 * product) now live only as native Commerce read kinds. Expected literals
 * are the exact pre-retirement renders (owner projections substituted). */
describe('native Commerce hospitality-setup reads', () => {
  const cases = [
    {
      rd: 'RD_HOSPITALITY_SETUP_COMMERCE',
      wire: 'commerce_rd_hospitality_setup_commerce',
      sqlConst: 'SQL_HOSPITALITY_SETUP_COMMERCE',
      binds: 1,
      literal:
        'SELECT s.currency,s.chart_id,c.base_currency chart_currency,c.status chart_status FROM commerce_settings s LEFT JOIN (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c ON c.id=s.chart_id AND c.company_id=s.company_id WHERE s.company_id=?',
    },
    {
      rd: 'RD_HOSPITALITY_SETUP_PRODUCTS',
      wire: 'commerce_rd_hospitality_setup_products',
      sqlConst: 'SQL_HOSPITALITY_SETUP_PRODUCTS',
      binds: 1,
      literal:
        'SELECT p.id,p.name,p.sku,p.unit,p.price_minor,p.tax_bps,p.version,c.kind,c.station,c.recipe_json,COALESCE(c.version,0) catalog_version FROM commerce_products p LEFT JOIN (SELECT "product_id","company_id","barcode","category","kind","station","recipe_json","modifiers_json","tax_inclusive","version","enabled","image_id" FROM pos_catalog) c ON c.product_id=p.id WHERE p.company_id=? AND p.status=\'active\' ORDER BY p.name',
    },
    {
      rd: 'RD_HOSPITALITY_SETUP_STOCK',
      wire: 'commerce_rd_hospitality_setup_stock',
      sqlConst: 'SQL_HOSPITALITY_SETUP_STOCK',
      binds: 2,
      literal:
        'SELECT COUNT(*) n FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND w.branch_id=? AND s.quantity_milli>0',
    },
    {
      rd: 'RD_POS_CORE_CATALOG_PRODUCT',
      wire: 'commerce_rd_pos_core_catalog_product',
      sqlConst: 'SQL_POS_CORE_CATALOG_PRODUCT',
      binds: 3,
      literal:
        'SELECT p.*,c.kind,c.station,c.recipe_json,c.modifiers_json,c.tax_inclusive,c.version catalog_version FROM commerce_products p JOIN (SELECT "product_id","company_id","barcode","category","kind","station","recipe_json","modifiers_json","tax_inclusive","version","enabled","image_id" FROM pos_catalog) c ON c.product_id=p.id AND c.company_id=p.company_id AND c.enabled=true JOIN (SELECT "register_id","product_id","enabled" FROM pos_register_catalog) rc ON rc.product_id=c.product_id AND rc.register_id=? AND rc.enabled=true WHERE p.id=? AND p.company_id=? AND p.status=\'active\'',
    },
  ];

  it('keeps byte-exact Rust literals with exact binds and digests', () => {
    const plans = readFileSync(adapters('native_commerce_read_sql.rs'), 'utf8');
    for (const { rd, wire, sqlConst, binds, literal } of cases) {
      expect(plans, wire).toContain(`pub const ${rd}: &str = "${wire}";`);
      const match = plans.match(new RegExp(`const ${sqlConst}: &str =\\s*"((?:[^"\\\\]|\\\\.)*)";`));
      expect(match, sqlConst).not.toBeNull();
      const sql = JSON.parse(`"${match![1]}"`) as string;
      expect(sql, wire).toBe(literal);
      expect(sql.length, wire).toBe(literal.length);
      expect(createHash('sha256').update(sql).digest('hex'), wire).toBe(
        createHash('sha256').update(literal).digest('hex'),
      );
      expect(sql.split('?').length - 1, wire).toBe(binds);
      expect(plans, wire).toContain(`kind: ${rd},\n    sql: ${sqlConst},\n    bind_count: ${binds},`);
    }
  });

  it('cuts both TS factories to strict native kinds with no SQL or projection imports left', () => {
    const hospitality = readFileSync(adapters('pms-hospitality-setup-facts.ts'), 'utf8');
    for (const wire of [
      'commerce_rd_hospitality_setup_commerce',
      'commerce_rd_hospitality_setup_products',
      'commerce_rd_hospitality_setup_stock',
    ])
      expect(hospitality, wire).toContain(`'${wire}'`);
    expect(hospitality).toContain(
      "nativeCommerceReadFirst<SqlValueRow>('commerce_rd_hospitality_setup_commerce', [facts.company], db)",
    );
    expect(hospitality).toContain(
      "nativeCommerceReadAll<SqlValueRow>('commerce_rd_hospitality_setup_products', [facts.company], db)",
    );
    expect(hospitality).toContain(
      "nativeCommerceReadFirst<SqlValueRow>('commerce_rd_hospitality_setup_stock', [facts.company, facts.branch], db)",
    );
    const posCore = readFileSync(adapters('pos-core-facts.ts'), 'utf8');
    expect(posCore).toContain(
      "nativeCommerceReadFirst<SqlValueRow>('commerce_rd_pos_core_catalog_product', [facts.register_id, facts.productId, facts.company], db)",
    );
    for (const text of [hospitality, posCore]) {
      expect(text).not.toContain('SELECT ');
      expect(text).not.toContain('ProjectionSources');
      expect(text).not.toMatch(/\b(one|all)\(db,/);
    }
  });
});
