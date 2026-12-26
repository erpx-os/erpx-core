import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
const workflow = vi.hoisted(() => ({ assertionPlan: vi.fn() }));
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({ assertionPlan: workflow.assertionPlan }));
import {
  nativePosShiftsStatement,
  nativePosTablesStatement,
  nativePosCashMovementsStatement,
  nativePosStartupRegistersStatement,
  nativePosCommerceAttachmentImageStatement,
  nativePosRegisterByNameStatement,
  nativePosOpenShiftByRegisterStatement,
  nativePosRegistersByKindStatement,
  nativePosRestaurantRegisterPropertyStatement,
  nativePosOpenShiftByIdStatement,
  nativePosKeyedSettingsStatement,
  nativePosKeyedSettingsCurrencyAccountsStatement,
  nativePosKeyedSettingsPreparedStateStatement,
  nativePosKeyedReceiptByIdStatement,
  nativePosKeyedSaleDocumentStatement,
  nativePosKeyedPreparedDayCloseStatement,
  nativePosKeyedPendingReversalStatement,
  nativePosKeyedReversalBySaleStatement,
  nativePosSalesEvidenceStatement,
  nativePosSaleByIdStatement,
  nativePosSaleByIdLockStatement,
  nativePosSettingsCurrencyStatement,
  nativePosPostingJournalStatement,
  nativePosRegisterCatalogStatement,
  nativePosRegisterByIdStatement,
  nativePosSettingsAccountsStatement,
  nativePosConnectionsStatement,
  nativePosPaymentByIdStatement,
  nativePosPaymentByIdPlainStatement,
  nativePosBookingConnectionStatement,
  nativePosStripeEntrypointJobsStatement,
  nativePosMovementSaleStatement,
  nativePosCatalogStatement,
  nativePosProductImagesStatement,
  nativePosPromptPayConnectionStatement,
  nativePosChargeConnectionStatement,
  nativePosConnectionAccountStatement,
  nativePosCounterPaymentConnectionStatement,
  nativePosAttachmentOwnerStatement,
  nativePosAttachmentGuard,
  nativePosAttachmentVersionStep,
  nativePosPackageObligationLock,
  nativePosProductImageReadStatement,
  nativePosProductImageLock,
  nativePosStartupSourceStateStatement,
  nativePosRecordSourceSaleLock,
  nativePosRecordSourceSaleReadStatement,
  nativePosRecordSourceSaleGuard,
  nativePosMetricHistoryScopeStatement,
  nativePosStartupEntryAutoStatement,
  nativePosFulfillmentByIdLockStatement,
  nativePosRegisterByIdLockStatement,
  nativePosReversalRequestLockStatement,
  nativePosSettingsCompanyLockStatement,
  nativePosRegistersByCompanyModeLockStatement,
  nativePosSettingsByCompanyLockStatement,
  nativePosCatalogByProductCompanyLockStatement,
  nativePosCatalogByProductLockStatement,
  nativePosCheckoutJobLockStatement,
  nativePosReadyConnectionLockStatement,
  nativePosUnmappedSettlementLockStatement,
  nativePosPaidPayoutSettlementLockStatement,
  nativePosExceptionJobLockStatement,
  nativePosRefundPaymentJoinLockStatement,
  nativePosRefundPaymentByIdLockStatement,
  nativePosRefundByIdLockStatement,
} from '../../../modules/pos/server/src/adapters/native-pos-core-statement';
import { pmsHospitalitySetupPosFacts } from '../../../modules/pos/server/src/adapters/pms-hospitality-setup-facts';
import { pmsPosFacts } from '../../../modules/pos/server/src/adapters/pms-command-facts';
import { pmsBookingChangeFacts } from '../../../modules/pos/server/src/adapters/pms-booking-change-facts';
import { pmsCounterPaymentFacts } from '../../../modules/pos/server/src/adapters/pms-counter-payment-facts';
import { stripeEntrypointFacts } from '../../../modules/pos/server/src/adapters/stripe-entrypoint-facts';
import { nativePosLock } from '../../../modules/pos/server/src/adapters/native-pos-lock';
import { posAttachmentReadSourceLocks } from '../../../modules/pos/server/src/adapters/attachment-read-sources';
import { commerceAttachmentPosSourceLocks } from '../../../modules/pos/server/src/adapters/commerce-attachment-sources';
import { posFinanceRecordSourceReadLocks } from '../../../modules/pos/server/src/adapters/finance-record-sources';
import { posInitialPhysicalStockAccountingLocks } from '../../../modules/pos/server/src/adapters/initial-physical-stock-sources';
import { posStartupSourceReadLocks } from '../../../modules/pos/server/src/adapters/startup-sources';
import { posOwnerConfig, startNativeTransport, wireRequests, type NativeTransport } from '../../support/native-transport/server';

const previous = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
});
const scope = { company: 'company', branch: 'branch', branch2: 'branch' };

afterEach(async () => {
  await server.close();
  if (previous === undefined) delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
  else process.env.ERPX_NATIVE_POS_OWNER_CONFIG = previous;
});

function mockDb(seen: { sql?: string; values?: unknown[] }, rows: unknown[] = []) {
  return {
    prepare: (sql: string) => ({
      bind: (...values: unknown[]) => {
        seen.sql = sql;
        seen.values = values;
        return { all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }) };
      },
    }),
  };
}

const reply = (sql: string, values: unknown[] = ['company', 'branch', 'branch']) =>
  server.enqueueJson({ data: { sql, values } });

describe('native POS core workspace read bridge (shifts family)', () => {
  it.each([
    ['pos_core_shifts', nativePosShiftsStatement, 'SELECT s.*,r.name register_name FROM pos_shifts s'],
    ['pos_core_tables', nativePosTablesStatement, 'SELECT t.* FROM pos_tables t'],
    ['pos_core_cash_movements', nativePosCashMovementsStatement, 'SELECT m.*,s.register_id FROM pos_cash_movements m'],
    ['pos_core_startup_registers', nativePosStartupRegistersStatement, 'SELECT id,branch_id,warehouse_id,name,mode,active,version FROM pos_registers WHERE company_id=?'],
  ] as const)('requests the owner kind %s with Company/branch scope only', async (kind, bridge, sql) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    reply(sql);
    const seen: { sql?: string; values?: unknown[] } = {};
    const rows = [{ id: 'row' }];
    const result = await bridge(mockDb(seen, rows) as never, scope);
    expect(result).toEqual(rows);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(init.method).toBe('POST');
    expect(init.headers['x-erpx-context-company']).toBe('company');
    expect(init.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind, values: ['company', 'branch', 'branch'] });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(['company', 'branch', 'branch']);
  });

  it('keeps the retired startup register literal out of the TS adapter', async () => {
    const { readFileSync } = await import('node:fs');
    const startup = readFileSync(new URL('../../../modules/pos/server/src/adapters/startup.ts', import.meta.url), 'utf8');
    expect(startup).not.toContain('SELECT id,branch_id,warehouse_id,name,mode,active,version FROM pos_registers');
    expect(startup).toContain('nativePosStartupRegistersStatement(database');
  });

  it('requests the Commerce attachment image witness from the owner registry', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT jsonb_build_object('catalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id) FROM pos_catalog c WHERE c.product_id=? AND c.company_id=?),'registers',(SELECT jsonb_agg(jsonb_build_object('selection',to_jsonb(s),'register',to_jsonb(r)) ORDER BY s.register_id) FROM pos_register_catalog s JOIN pos_registers r ON r.id=s.register_id AND r.company_id=? WHERE s.product_id=?))::text image";
    const values = ['product', 'company', 'company', 'product'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const expectedRows = [{ id: 'row' }];
    const db = {
      prepare: (s: string) => ({
        bind: (...v: unknown[]) => {
          seen.sql = s; seen.values = v;
          return { first: async () => expectedRows[0], all: async () => ({ results: expectedRows }) };
        },
      }),
    };
    const result = await nativePosCommerceAttachmentImageStatement(db as never, 'company', 'product');
    expect(result).toEqual(expectedRows[0]);
    const [url, init] = wireRequests(server)[0] as [string, RequestInit & { body: string }];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind: 'pos_core_keyed_commerce_attachment_image', values });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
    expect(seen.sql!.match(/\?/g)).toHaveLength(4);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|pg_advisory|pms_sources|commerce_/);
  });

  it('keeps the retired Commerce attachment image literal out of the TS adapter', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/commerce-attachment-sources.ts', import.meta.url), 'utf8');
    expect(source).not.toContain("jsonb_build_object('catalog'");
    expect(source).toContain('nativePosCommerceAttachmentImageStatement<{image:string}>');
    expect(source).toContain("nativePosLock('pos_lock_commerce_attachment_sources',database)");
    expect(source).not.toContain('LOCK TABLE');
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosShiftsStatement(mockDb({}) as never, scope)).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('serves the hospitality-setup tables read from the native registry, not local SQL', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT t.* FROM pos_tables t JOIN pos_registers r ON r.id=t.register_id';
    reply(sql);
    const seen: { sql?: string; values?: unknown[] } = {};
    const db = mockDb(seen, [{ id: 'table' }]);
    const prepare = vi.spyOn(db, 'prepare');
    const rows = await pmsHospitalitySetupPosFacts(db as never).tables({ company: 'company', branch: 'branch' });
    expect(rows).toEqual([{ id: 'table' }]);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'company',
      kind: 'pos_core_tables',
      values: ['company', 'branch', 'branch'],
    });
    // The only prepared SQL is the registry's authoritative statement returned
    // by the native service; no inline pos_tables literal runs locally.
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.sql).not.toContain('r.branch_id=?');
  });

  it('serves the hospitality-setup settings read from the native registry, not local SQL', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT enabled,currency FROM pos_settings WHERE company_id=?';
    const values = ['company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { enabled: true, currency: 'THB' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await pmsHospitalitySetupPosFacts(db as never).settings({ company: 'company' });
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'company',
      kind: 'core_readpossettingsenabledcurrency_537',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('serves the hospitality-setup restaurant registers read from the native registry, not local SQL', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT id,name,warehouse_id,mode FROM pos_registers WHERE company_id=? AND branch_id=? AND active=true AND mode='restaurant'";
    const values = ['company', 'branch'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const rows = [{ id: 'register', name: 'Main', warehouse_id: 'wh', mode: 'restaurant' }];
    const db = mockDb(seen, rows);
    const prepare = vi.spyOn(db, 'prepare');
    const result = await pmsHospitalitySetupPosFacts(db as never).registers({ company: 'company', branch: 'branch' });
    expect(result).toEqual(rows);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'company',
      kind: 'core_readposrestaurantregisters_538',
      values,
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for both hospitality-setup reads when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    const facts = pmsHospitalitySetupPosFacts({} as never);
    await expect(facts.settings({ company: 'company' })).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    await expect(facts.registers({ company: 'company', branch: 'branch' })).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the executive-evidence sale row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT s.id source_id,s.id sale_id,'sale' source_type,s.number receipt_number,s.business_date FROM pos_sales s WHERE s.id=? AND s.company_id=?";
    const values = ['sale', 'company', 'branch', 'branch', 'THB', '2026-01-01', '2026-01-31'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { sale_id: 'sale', amount_minor: '100' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const facts = {
      id: 'sale', company: 'company', branch: 'branch', branch2: 'branch',
      currency: 'THB', from: '2026-01-01', to: '2026-01-31',
    };
    const result = await nativePosSalesEvidenceStatement(db as never, facts);
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'company',
      kind: 'core_readpossales3_520',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the evidence read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    const facts = {
      id: 'sale', company: 'company', branch: null, branch2: null,
      currency: 'THB', from: '2026-01-01', to: '2026-01-31',
    };
    await expect(nativePosSalesEvidenceStatement({} as never, facts)).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the by-id sale row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_sales WHERE id=?';
    const values = ['sale-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { id: 'sale-1', number: 'S-1', state: 'completed' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await nativePosSaleByIdStatement(db as never, 'sale-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'system',
      kind: 'core_readpossalesbyid_521',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the by-id sale read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosSaleByIdStatement({} as never, 'sale-1')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the settings-currency row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT currency FROM pos_settings WHERE company_id=?';
    const values = ['company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { currency: 'THB' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await nativePosSettingsCurrencyStatement(db as never, 'company');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'company',
      kind: 'core_readpossettingscurrency_522',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the settings-currency read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosSettingsCurrencyStatement({} as never, 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the posting-journal id from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT journal_id FROM pos_postings WHERE source_key=?';
    const values = ['posting-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { journal_id: 'journal-1' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await nativePosPostingJournalStatement(db as never, 'posting-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'system',
      kind: 'core_readpospostingsjournal_523',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the posting-journal read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosPostingJournalStatement({} as never, 'posting-1')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the register-catalog membership row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT rc.product_id FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=? AND r.branch_id=? AND r.company_id=?';
    const values = ['product-1', 'branch-1', 'company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { product_id: 'product-1' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await nativePosRegisterCatalogStatement(db as never, 'product-1', 'branch-1', 'company');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({
      company: 'company',
      kind: 'core_readposregistercatalog_524',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the register-catalog read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosRegisterCatalogStatement({} as never, 'product-1', 'branch-1', 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the settings accounts row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT accounts_json FROM pos_settings WHERE company_id=?';
    const values = ['company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { accounts_json: '{"bank":"bank-1"}' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await nativePosSettingsAccountsStatement(db as never, 'company');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({
      company: 'company',
      kind: 'core_readpossettingsaccounts_525',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the settings accounts read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosSettingsAccountsStatement({} as never, 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the by-company connection row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_connections WHERE company_id=?';
    const values = ['company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { company_id: 'company', account_id: 'acct_1', state: 'ready' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const result = await nativePosConnectionsStatement(db as never, 'company');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({
      company: 'company',
      kind: 'stripe_readposconnections_526',
      values,
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the connections read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosConnectionsStatement({} as never, 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it.each([
    ['booking-change', () => pmsBookingChangeFacts, 'readPosSettings'],
    ['counter-payment', () => pmsCounterPaymentFacts, 'readPosSettings'],
  ] as const)('serves the PMS %s accounts read from the native registry, not local SQL', async (_name, factory, method) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT accounts_json FROM pos_settings WHERE company_id=?';
    server.enqueueJson({ data: { sql, values: ['company'] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { accounts_json: '{"bank":"bank-1"}' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    // Only the accounts read is exercised here; the sole prepared SQL is the
    // registry statement returned by the native service, never a local literal.
    const facts = (factory()(db as never) as Record<string, (arg: { companyId: string }) => Promise<unknown>>)[method];
    await expect(facts({ companyId: 'company' })).resolves.toEqual(row);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'company',
      kind: 'core_readpossettingsaccounts_525',
      values: ['company'],
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(['company']);
  });

  it('requests the Stripe by-id payment row from the native registry with the FOR UPDATE lock', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_payments WHERE id=? FOR UPDATE';
    const values = ['payment-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { id: 'payment-1', state: 'pending' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosPaymentByIdStatement(db as never, 'payment-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'system',
      kind: 'stripe_readpospaymentsbyid_527',
      values,
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.sql).toContain('FOR UPDATE');
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the by-id payment read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosPaymentByIdStatement({} as never, 'payment-1')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps the Stripe by-id payment read on the native registry with no local SQL', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-stripe.ts', import.meta.url), 'utf8');
    expect(source.match(/nativePosPaymentByIdStatement<PosRow>\(db, facts\.id\)/g)).toHaveLength(1);
    expect(source).not.toContain('SELECT * FROM pos_payments WHERE id=? FOR UPDATE');
  });

  it('requests the by-id sale row from the native registry with the FOR UPDATE lock (lane822)', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_sales WHERE id=? FOR UPDATE';
    const values = ['sale-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { id: 'sale-1', state: 'open' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosSaleByIdLockStatement(db as never, 'sale-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'system',
      kind: 'core_readpossaleslock_542',
      values,
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.sql).toContain('FOR UPDATE');
    expect(seen.values).toEqual(values);
  });

  it('requests the by-id fulfillment row from the native registry with the FOR UPDATE lock (lane876)', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_fulfillments WHERE id=? FOR UPDATE';
    const values = ['fulfillment-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { id: 'fulfillment-1', state: 'draft' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosFulfillmentByIdLockStatement(db as never, 'fulfillment-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'system',
      kind: 'core_readposfulfillmentslock_543',
      values,
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.sql).toContain('FOR UPDATE');
    expect(seen.values).toEqual(values);
  });

  it('keeps all sixteen pos-core row-lock reads on the native registry with no local SQL (lane876)', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    const owner = readFileSync(new URL('../../../modules/pos/server/src/adapters/owner_writes.rs', import.meta.url), 'utf8');
    const cases: ReadonlyArray<readonly [string, string]> = [
      ['SELECT * FROM pos_fulfillments WHERE id=? FOR UPDATE', 'nativePosFulfillmentByIdLockStatement(db, facts.itemId)'],
      ['SELECT * FROM pos_registers WHERE id=? FOR UPDATE', "nativePosOne(db, facts.company, 'core_readposregisterslock_544', [facts.id])"],
      ['SELECT * FROM pos_room_charge_reversal_requests WHERE id=? FOR UPDATE', 'nativePosReversalRequestLockStatement(db, id)'],
      ['SELECT company_id FROM pos_settings WHERE company_id=? FOR UPDATE', 'nativePosSettingsCompanyLockStatement<PosRow>(db, facts.company)'],
      ['SELECT * FROM pos_registers WHERE company_id=? AND mode=? ORDER BY name,id FOR UPDATE', 'nativePosRegistersByCompanyModeLockStatement(db, facts.company, facts.mode)'],
      ['SELECT * FROM pos_settings WHERE company_id=? FOR UPDATE', 'nativePosSettingsByCompanyLockStatement(db, facts.company)'],
      ['SELECT * FROM pos_catalog WHERE product_id=? AND company_id=? FOR UPDATE', 'nativePosCatalogByProductCompanyLockStatement(db, facts.productId, facts.company)'],
      ['SELECT * FROM pos_catalog WHERE product_id=? FOR UPDATE', 'nativePosCatalogByProductLockStatement(db, facts.productId)'],
      ["SELECT state FROM pos_jobs WHERE record_id=? AND kind='checkout' FOR UPDATE", 'nativePosCheckoutJobLockStatement(db, facts.id)'],
      ["SELECT * FROM pos_connections WHERE company_id=? AND state='ready' FOR UPDATE", 'nativePosReadyConnectionLockStatement(db, facts.company)'],
      ["SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND state='unmapped' FOR UPDATE", 'nativePosUnmappedSettlementLockStatement(db, facts.id, facts.company)'],
      ["SELECT * FROM pos_settlements WHERE id=? AND company_id=? AND kind='payout' AND state='paid' FOR UPDATE", 'nativePosPaidPayoutSettlementLockStatement(db, facts.id, facts.company)'],
      ["SELECT * FROM pos_jobs WHERE id=? AND company_id=? AND state='exception' AND last_error IS DISTINCT FROM 'POS_LEGACY_REFRESH_MOVED_TO_NATIVE' FOR UPDATE", 'nativePosExceptionJobLockStatement(db, facts.id, facts.company)'],
      ['SELECT r.id,r.version,r.state refund_state,rp.state payout_state,rp.provider_id,p.method,p.payer_email FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id JOIN pos_payments p ON p.id=rp.payment_id WHERE rp.id=? AND r.company_id=? AND p.company_id=? FOR UPDATE OF rp,r', 'nativePosRefundPaymentJoinLockStatement(db, facts.record_id, facts.company, facts.company2)'],
      ['SELECT * FROM pos_refund_payments WHERE id=? FOR UPDATE', 'nativePosRefundPaymentByIdLockStatement(db, facts.refundPaymentId)'],
      ['SELECT * FROM pos_refunds WHERE id=? FOR UPDATE', 'nativePosRefundByIdLockStatement(db, facts.refund_id)'],
    ];
    expect(cases).toHaveLength(16);
    for (const [sql, call] of cases) {
      expect(source).not.toContain(sql);
      expect(source).toContain(call);
      expect(owner).toContain(sql);
    }
    expect(source.match(/FOR UPDATE/g)).toBeNull();
    expect(source).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
  });

  it('keeps the by-id sale lock read on the native registry with no local SQL (lane822)', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    expect(source.match(/nativePosSaleByIdLockStatement\(db, facts\.saleId\)/g)).toHaveLength(1);
    expect(source.match(/nativePosSaleByIdLockStatement\(db, facts\.sale_id\)/g)).toHaveLength(1);
    expect(source).not.toContain('SELECT * FROM pos_sales WHERE id=? FOR UPDATE');
    const owner = readFileSync(new URL('../../../modules/pos/server/src/adapters/owner_writes.rs', import.meta.url), 'utf8');
    expect(owner).toContain('CORE_READPOSSALESLOCK_542 => r#"SELECT * FROM pos_sales WHERE id=? FOR UPDATE"#');
  });

  it('requests the plain by-id payment row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_payments WHERE id=?';
    const values = ['payment-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { id: 'payment-1', state: 'succeeded' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosPaymentByIdPlainStatement(db as never, 'payment-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    expect(JSON.parse(wireRequests(server)[0][1].body)).toEqual({
      company: 'system',
      kind: 'core_readpospaymentbyid_541',
      values,
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.sql).not.toContain('FOR UPDATE');
    expect(seen.values).toEqual(values);
  });

  it('keeps the plain by-id payment reads on the native registry with no local SQL', async () => {
    const { readFileSync } = await import('node:fs');
    for (const file of ['pos-stripe.ts', 'pos-core.ts']) {
      const source = readFileSync(new URL(`../../../modules/pos/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(source).not.toContain("one(db, 'SELECT * FROM pos_payments WHERE id=?', facts.payment_id)");
    }
    const stripe = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-stripe.ts', import.meta.url), 'utf8');
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    expect(stripe.match(/nativePosPaymentByIdPlainStatement\(db, facts\.payment_id\)/g)).toHaveLength(1);
    expect(core.match(/nativePosPaymentByIdPlainStatement\(db, facts\.payment_id\)/g)).toHaveLength(1);
  });

  it('requests the PMS booking connection row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true";
    const values = ['company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { account_id: 'acct_1', livemode: false, card_enabled: true, promptpay_enabled: false };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosBookingConnectionStatement(db as never, 'company');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(init.method).toBe('POST');
    expect(JSON.parse(init.body)).toEqual({
      company: 'company',
      kind: 'stripe_readposbookingconnection_528',
      values,
    });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the booking connection read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosBookingConnectionStatement({} as never, 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('serves the PMS booking connection read from the native registry with no local SQL', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true";
    server.enqueueJson({ data: { sql, values: ['company'] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { account_id: 'acct_1', livemode: false, card_enabled: true, promptpay_enabled: false };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    await expect(pmsBookingChangeFacts(db as never).readPosConnections({ companyId: 'company' })).resolves.toEqual(row);
    expect(server.requests).toHaveLength(1);
    for (const call of wireRequests(server))
      expect(JSON.parse(call[1].body)).toEqual({
        company: 'company',
        kind: 'stripe_readposbookingconnection_528',
        values: ['company'],
      });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(['company']);
  });

  it('keeps no byte-identical PMS booking connection SQL literal in the TS adapters', async () => {
    const { existsSync, readFileSync } = await import('node:fs');
    expect(existsSync(new URL('../../../modules/pos/server/src/adapters/pms-booking-facts.ts', import.meta.url))).toBe(false);
    const literal = "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true";
    for (const file of ['pms-booking-change-facts.ts']) {
      const source = readFileSync(new URL(`../../../modules/pos/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(source).not.toContain(literal);
      expect(source).toContain('nativePosBookingConnectionStatement');
    }
  });

  it('requests the Stripe entrypoint jobs rows from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT id,kind,state,last_error,payload_json FROM pos_jobs WHERE company_id=? AND kind IN ('connect','connect_refresh') ORDER BY created_at DESC LIMIT 10";
    const values = ['company'];
    const rows = [{ id: 'job', kind: 'connect', state: 'completed', last_error: null, payload_json: '{}' }];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }) };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosStripeEntrypointJobsStatement(db as never, 'company');
    expect(result.results).toEqual(rows);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind: 'stripe_readposjobsentrypoint_529', values });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the Stripe entrypoint jobs read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosStripeEntrypointJobsStatement({} as never, 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('serves both Stripe entrypoint reads from the native registry with no local SQL', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const connectionSql = 'SELECT * FROM pos_connections WHERE company_id=?';
    const jobsSql = "SELECT id,kind,state,last_error,payload_json FROM pos_jobs WHERE company_id=? AND kind IN ('connect','connect_refresh') ORDER BY created_at DESC LIMIT 10";
    const connectionRow = { company_id: 'company', account_id: 'acct_1', state: 'ready' };
    const jobRows = [{ id: 'job', kind: 'connect', state: 'completed', last_error: null, payload_json: '{}' }];
    server.enqueueJson({ data: { sql: connectionSql, values: ['company'] } });
    server.enqueueJson({ data: { sql: jobsSql, values: ['company'] } });
    const seen: { sql?: string; values?: unknown[] }[] = [];
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.push({ sql: text, values: bound });
          return {
            first: async () => connectionRow,
            all: async () => ({ results: jobRows, success: true, meta: { changes: 0, duration: 0 } }),
          };
        },
      }),
    };
    const facts = stripeEntrypointFacts(db as never);
    await expect(facts.connection('company')).resolves.toEqual(connectionRow);
    const jobs = await facts.jobs('company');
    expect(jobs.results).toEqual(jobRows);
    expect(server.requests).toHaveLength(2);
    const kinds = wireRequests(server).map((call: unknown[]) => String(JSON.parse(String((call[1] as { body: string }).body)).kind));
    expect(kinds).toEqual(['stripe_readposconnections_526', 'stripe_readposjobsentrypoint_529']);
    expect(seen.map(entry => entry.sql)).toEqual([connectionSql, jobsSql]);
    expect(seen.map(entry => entry.values)).toEqual([['company'], ['company']]);
  });

  it('keeps no byte-identical Stripe entrypoint SQL literal in the TS adapter', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/stripe-entrypoint-facts.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('SELECT * FROM pos_connections WHERE company_id=?');
    expect(source).not.toContain('SELECT id,kind,state,last_error,payload_json FROM pos_jobs');
    expect(source).toContain('nativePosConnectionsStatement');
    expect(source).toContain('nativePosStripeEntrypointJobsStatement');
  });

  it('requests the presentation movement-sale projection from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT l.sale_id FROM pos_stock_moves m JOIN pos_lines l ON l.fulfillment_id=m.fulfillment_id JOIN pos_sales s ON s.id=l.sale_id WHERE m.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) ORDER BY s.created_at LIMIT 1';
    const values = ['movement', 'company', null, null];
    const rows = [{ sale_id: 'sale' }];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => rows[0] };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosMovementSaleStatement(db as never, 'movement', 'company', null);
    expect(result).toEqual(rows[0]);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind: 'pos_readposmovementsale_530', values });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the movement-sale read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosMovementSaleStatement({} as never, 'movement', 'company', null)).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps no byte-identical movement-sale SQL literal in the TS adapter', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/movement-presentation-query.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('SELECT l.sale_id FROM pos_stock_moves');
    expect(source).toContain('nativePosMovementSaleStatement');
  });

  it('requests the product-image catalog guard row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT product_id,version FROM pos_catalog WHERE product_id=? AND company_id=?';
    const values = ['product-1', 'company'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { product_id: 'product-1', version: 3 };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosCatalogStatement(db as never, 'product-1', 'company');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind: 'images_readposcatalog_531', values });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the product-image catalog guard read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosCatalogStatement({} as never, 'product-1', 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('requests the product-image attachment-source guard row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT attachment_source_id FROM pos_product_images WHERE id=? AND company_id=? AND product_id=?';
    const values = ['image-1', 'company', 'product-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { attachment_source_id: 'source-1' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosProductImagesStatement(db as never, 'image-1', 'company', 'product-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind: 'images_readposproductimages_532', values });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
  });

  it('fails closed for the product-image attachment-source guard read when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosProductImagesStatement({} as never, 'image-1', 'company', 'product-1')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps no byte-identical product-image guard SQL literal in the TS adapter', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-images.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('SELECT product_id,version FROM pos_catalog');
    expect(source).not.toContain('SELECT attachment_source_id FROM pos_product_images');
    expect(source).toContain('nativePosCatalogStatement');
    expect(source).toContain('nativePosProductImagesStatement');
  });
});

describe('native POS PMS/counter connection read bridge (SELECT-only family)', () => {
  const cases = [
    {
      name: 'PromptPay/daily-payout probe',
      kind: 'pms_readposconnectionspromptpay_533',
      sql: "SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'",
      values: ['company'],
      bridge: nativePosPromptPayConnectionStatement,
      args: ['company'] as const,
    },
    {
      name: 'card/PromptPay charge-readiness probe',
      kind: 'pms_readposconnectionscharge_534',
      sql: "SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true) AND (livemode=false OR ?='true')",
      values: ['company', 'true'],
      bridge: nativePosChargeConnectionStatement,
      args: ['company', 'true'] as const,
    },
    {
      name: 'account/livemode probe',
      kind: 'pms_readposconnectionsaccount_535',
      sql: "SELECT account_id,livemode FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true)",
      values: ['company'],
      bridge: nativePosConnectionAccountStatement,
      args: ['company'] as const,
    },
    {
      name: 'counter-payment readiness read',
      kind: 'counter_readposconnectionreadiness_536',
      sql: "SELECT * FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'",
      values: ['company'],
      bridge: nativePosCounterPaymentConnectionStatement,
      args: ['company'] as const,
    },
  ] as const;

  it.each(cases)('requests the $name from the native owner registry only', async ({ kind, sql, values, bridge, args }) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { account_id: 'acct_1', livemode: false };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await (bridge as (db: never, ...rest: string[]) => Promise<unknown>)(db as never, ...args);
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/company/pos/owner-write`);
    expect(init.method).toBe('POST');
    expect(init.headers['x-erpx-context-company']).toBe('company');
    expect(JSON.parse(init.body)).toEqual({ company: 'company', kind, values });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE/);
  });

  it.each(cases)('fails closed for $name when the native owner service is unconfigured', async ({ bridge, args }) => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect((bridge as (db: never, ...rest: string[]) => Promise<unknown>)({} as never, ...args)).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('serves all three PMS command connection probes from the native registry', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const byKind: Record<string, { sql: string; values: unknown[] }> = {
      pms_readposconnectionspromptpay_533: { sql: "SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'", values: ['company'] },
      pms_readposconnectionscharge_534: { sql: "SELECT 1 FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true) AND (livemode=false OR ?='true')", values: ['company', 'false'] },
      pms_readposconnectionsaccount_535: { sql: "SELECT account_id,livemode FROM pos_connections WHERE company_id=? AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true)", values: ['company'] },
    };
    server.enqueueJson({ data: byKind.pms_readposconnectionspromptpay_533! });
    server.enqueueJson({ data: byKind.pms_readposconnectionscharge_534! });
    server.enqueueJson({ data: byKind.pms_readposconnectionsaccount_535! });
    const seen: string[] = [];
    const db = {
      prepare: (text: string) => ({
        bind: () => {
          seen.push(text);
          return { first: async () => ({ account_id: 'acct_1', livemode: false }) };
        },
      }),
    };
    const facts = pmsPosFacts(db as never);
    await facts.readPosConnections({ companyId: 'company' });
    await facts.readPosConnections2({ companyId: 'company', fact1: 'false' });
    await facts.readPosConnections3({ companyId: 'company' });
    expect(server.requests).toHaveLength(3);
    expect(server.requests.map(request => request.json<{ kind: string }>().kind)).toEqual([
      'pms_readposconnectionspromptpay_533',
      'pms_readposconnectionscharge_534',
      'pms_readposconnectionsaccount_535',
    ]);
    expect(seen).toEqual([
      byKind.pms_readposconnectionspromptpay_533.sql,
      byKind.pms_readposconnectionscharge_534.sql,
      byKind.pms_readposconnectionsaccount_535.sql,
    ]);
  });

  it('keeps no byte-identical PMS/counter connection SQL literal in the TS adapters', async () => {
    const { readFileSync } = await import('node:fs');
    const command = readFileSync(new URL('../../../modules/pos/server/src/adapters/pms-command-facts.ts', import.meta.url), 'utf8');
    const counter = readFileSync(new URL('../../../modules/pos/server/src/adapters/pms-counter-payment-facts.ts', import.meta.url), 'utf8');
    for (const source of [command, counter]) {
      expect(source).not.toContain('FROM pos_connections');
      expect(source).not.toMatch(/FOR UPDATE|FOR SHARE/);
    }
    expect(command).toContain('nativePosPromptPayConnectionStatement');
    expect(command).toContain('nativePosChargeConnectionStatement');
    expect(command).toContain('nativePosConnectionAccountStatement');
    expect(counter).toContain('nativePosCounterPaymentConnectionStatement');
  });
});

describe('native POS by-id register read (byte-identical SELECT-only family)', () => {
  it('requests the by-id register row from the native owner registry only', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT * FROM pos_registers WHERE id=?';
    const values = ['register-1'];
    server.enqueueJson({ data: { sql, values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const row = { id: 'register-1', name: 'Main' };
    const db = {
      prepare: (text: string) => ({
        bind: (...bound: unknown[]) => {
          seen.sql = text;
          seen.values = bound;
          return { first: async () => row };
        },
      }),
    };
    const prepare = vi.spyOn(db, 'prepare');
    const result = await nativePosRegisterByIdStatement(db as never, 'register-1');
    expect(result).toEqual(row);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/system/pos/owner-write`);
    expect(init.method).toBe('POST');
    expect(JSON.parse(init.body)).toEqual({ company: 'system', kind: 'core_readposregisterbyid_539', values });
    expect(prepare).toHaveBeenCalledTimes(1);
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE/);
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosRegisterByIdStatement({} as never, 'register-1')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps no byte-identical by-id register SELECT literal in the TS adapters', async () => {
    const { readFileSync } = await import('node:fs');
    // The FOR UPDATE by-id register reads deliberately stay in TypeScript;
    // only the lock-free quoted literal must be gone.
    const literal = "'SELECT * FROM pos_registers WHERE id=?'";
    const readSource = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos.ts', import.meta.url), 'utf8');
    expect(readSource).not.toContain(literal);
    expect(readSource).toContain('nativePosRegisterByIdStatement');
    const coreSource = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    expect(coreSource).not.toContain(literal);
    expect(coreSource).toContain("nativePosOne(db, facts.company, 'core_readposregisterbyid_539', [facts.rid])");
  });
});

describe('native POS keyed register/shift/table reads (core read family)', () => {
  const cases = [
    {
      name: 'register by company/branch/name',
      kind: 'pos_core_register_by_name',
      sql: 'SELECT id FROM pos_registers WHERE company_id=? AND branch_id=? AND name=?',
      values: ['company', 'branch', 'Retail'],
      company: 'company',
      bridge: nativePosRegisterByNameStatement,
      args: [{ company: 'company', branchId: 'branch', registerName: 'Retail' }],
      rows: [{ id: 'register' }],
      all: false,
    },
    {
      name: 'open shift by register',
      kind: 'pos_core_open_shift_by_register',
      sql: "SELECT id FROM pos_shifts WHERE register_id=? AND state='open'",
      values: ['register'],
      company: '',
      bridge: nativePosOpenShiftByRegisterStatement,
      args: ['register'],
      rows: [{ id: 'shift-1' }],
      all: false,
    },
    {
      name: 'register ids by Company/branch/kind',
      kind: 'pos_core_registers_by_kind',
      sql: "SELECT id FROM pos_registers WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?<>'recipe' OR mode='restaurant')",
      values: ['company', 'branch', 'branch', 'recipe'],
      company: 'company',
      bridge: nativePosRegistersByKindStatement,
      args: [{ company: 'company', branchId: 'branch', branchId2: 'branch', kind: 'recipe' }],
      rows: [{ id: 'register' }],
      all: true,
    },
    {
      name: 'restaurant register id/property by id',
      kind: 'pos_core_restaurant_register_property',
      sql: "SELECT id,property_id FROM pos_registers WHERE id=? AND mode='restaurant'",
      values: ['register'],
      company: '',
      bridge: nativePosRestaurantRegisterPropertyStatement,
      args: ['register'],
      rows: [{ id: 'register', property_id: null }],
      all: false,
    },
    {
      name: 'open shift by id',
      kind: 'pos_core_open_shift_by_id',
      sql: "SELECT id FROM pos_shifts WHERE id=? AND state='open'",
      values: ['shift-1'],
      company: '',
      bridge: nativePosOpenShiftByIdStatement,
      args: ['shift-1'],
      rows: [{ id: 'shift-1' }],
      all: false,
    },
  ] as const;

  function keyedDb(seen: { sql?: string; values?: unknown[] }, rows: unknown[]) {
    return {
      prepare: (sql: string) => ({
        bind: (...values: unknown[]) => {
          seen.sql = sql;
          seen.values = values;
          return {
            first: async () => rows[0],
            all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }),
          };
        },
      }),
    };
  }

  it.each(cases)('requests the $name from the native core registry only', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ data: { sql: item.sql, values: [...item.values] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const db = keyedDb(seen, [...item.rows]);
    const result = await (item.bridge as (db: never, ...rest: unknown[]) => Promise<unknown>)(
      db as never, ...item.args,
    );
    expect(result).toEqual(item.all ? [...item.rows] : item.rows[0]);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/${item.company || 'system'}/pos/owner-write`);
    expect(init.method).toBe('POST');
    expect(init.headers['x-erpx-context-company']).toBe(item.company || 'system');
    expect(init.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(JSON.parse(init.body)).toEqual({ company: item.company || 'system', kind: item.kind, values: [...item.values] });
    expect(seen.sql).toBe(item.sql);
    expect(seen.values).toEqual([...item.values]);
    expect(seen.sql).toMatch(/^SELECT /);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE|FOR NO KEY UPDATE|LOCK TABLE|pg_advisory|INSERT|UPDATE |DELETE|RETURNING|pms_sources|pms_properties/);
    expect(seen.sql!.match(/\?/g)?.length).toBe(item.values.length);
  });

  it.each(cases)('fails closed for $name when the native owner service is unconfigured', async (item) => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(
      (item.bridge as (db: never, ...rest: unknown[]) => Promise<unknown>)({} as never, ...item.args),
    ).rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps the retired keyed SQL literals out of the TS core adapter', async () => {
    const { readFileSync } = await import('node:fs');
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    for (const item of cases) {
      expect(core).not.toContain(item.sql);
      expect(core).toContain(item.bridge.name);
    }
    // Lane876 row locks moved to the owner registry; PMS fragments moved in lane895.
    expect(core).not.toContain('SELECT * FROM pos_registers WHERE id=? FOR UPDATE');
    expect(core).toContain("nativePosOne(db, facts.company, 'core_readposregisterslock_544', [facts.id])");
    expect(core).not.toContain('pmsProjectionSources.pms_sources');
    expect(core).toContain('nativePosPmsSourcePropertyStatement(db, facts)');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    // Day-report and Stripe registries stay mounted in the owner registry.
    const owner = readFileSync(new URL('../../../modules/pos/server/src/adapters/owner_writes.rs', import.meta.url), 'utf8');
    expect(owner).toContain('crate::adapters::day_report_reads::SETTLEMENTS');
    expect(owner).toContain('crate::adapters::stripe_reads::REFUND_ID_BY_PROVIDER');
    expect(owner).toContain('crate::adapters::core_reads::REGISTER_BY_NAME');
    expect(owner).toContain('crate::adapters::core_reads::OPEN_SHIFT_BY_ID');
    const coreReads = readFileSync(new URL('../../../modules/pos/server/src/adapters/core_reads.rs', import.meta.url), 'utf8');
    expect(coreReads).toContain('"pos_core_table_by_name"');
    expect(coreReads).toContain('SELECT id FROM pos_tables WHERE register_id=? AND name=?');
    const statement = readFileSync(new URL('../../../modules/pos/server/src/adapters/native-pos-core-statement.ts', import.meta.url), 'utf8');
    expect(statement).not.toContain('nativePosTableByNameStatement');
  });
});

describe('native POS keyed core settings/receipt/day-close/reversal reads (core_keyed_reads family)', () => {
  const cases = [
    {
      name: 'settings row',
      kind: 'pos_core_keyed_settings',
      sql: 'SELECT * FROM pos_settings WHERE company_id=?',
      values: ['company'],
      company: 'company',
      bridge: nativePosKeyedSettingsStatement,
      args: ['company'],
      rows: [{ company_id: 'company', currency: 'THB' }],
      source: 'pos-core.ts',
    },
    {
      name: 'settings currency/accounts row',
      kind: 'pos_core_keyed_settings_currency_accounts',
      sql: 'SELECT currency,accounts_json FROM pos_settings WHERE company_id=?',
      values: ['company'],
      company: 'company',
      bridge: nativePosKeyedSettingsCurrencyAccountsStatement,
      args: ['company'],
      rows: [{ currency: 'THB', accounts_json: '{}' }],
      source: 'pos-stripe.ts',
    },
    {
      name: 'settings prepared-state row',
      kind: 'pos_core_keyed_settings_prepared_state',
      sql: 'SELECT version,accounting_prepared_by,accounting_approved_by FROM pos_settings WHERE company_id=?',
      values: ['company'],
      company: 'company',
      bridge: nativePosKeyedSettingsPreparedStateStatement,
      args: ['company'],
      rows: [{ version: 1, accounting_prepared_by: null, accounting_approved_by: null }],
      source: 'startup.ts',
    },
    {
      name: 'receipt by id',
      kind: 'pos_core_keyed_receipt_by_id',
      sql: 'SELECT * FROM pos_receipts WHERE id=?',
      values: ['receipt'],
      company: '',
      bridge: nativePosKeyedReceiptByIdStatement,
      args: ['receipt'],
      rows: [{ id: 'receipt' }],
      source: 'pos-core.ts',
    },
    {
      name: 'sale document snapshot',
      kind: 'pos_core_keyed_sale_document',
      sql: 'SELECT snapshot_json::text FROM pos_sale_documents WHERE sale_id=? AND company_id=?',
      values: ['sale', 'company'],
      company: 'company',
      bridge: nativePosKeyedSaleDocumentStatement,
      args: [{ id: 'sale', company: 'company' }],
      rows: [{ snapshot_json: '{}' }],
      source: 'pos.ts',
    },
    {
      name: 'prepared day close by scope',
      kind: 'pos_core_keyed_prepared_day_close',
      sql: "SELECT id FROM pos_day_closes WHERE company_id=? AND branch_id=? AND business_date=? AND state='prepared'",
      values: ['company', 'branch', '2027-01-15'],
      company: 'company',
      bridge: nativePosKeyedPreparedDayCloseStatement,
      args: [{ company_id: 'company', branch_id: 'branch', business_date: '2027-01-15' }],
      rows: [{ id: 'day-close' }],
      source: 'pos-core.ts',
    },
    {
      name: 'pending reversal request by sale',
      kind: 'pos_core_keyed_pending_reversal_request',
      sql: "SELECT id FROM pos_room_charge_reversal_requests WHERE sale_id=? AND state IN ('requested','pos_approved')",
      values: ['sale'],
      company: '',
      bridge: nativePosKeyedPendingReversalStatement,
      args: ['sale'],
      rows: [{ id: 'request' }],
      source: 'pos-core.ts',
    },
    {
      name: 'room charge reversal by sale',
      kind: 'pos_core_keyed_reversal_by_sale',
      sql: 'SELECT sale_id FROM pos_room_charge_reversals WHERE sale_id=?',
      values: ['sale'],
      company: '',
      bridge: nativePosKeyedReversalBySaleStatement,
      args: ['sale'],
      rows: [{ sale_id: 'sale' }],
      source: 'pos-core.ts',
    },
  ] as const;

  function keyedDb(seen: { sql?: string; values?: unknown[] }, rows: unknown[]) {
    return {
      prepare: (sql: string) => ({
        bind: (...values: unknown[]) => {
          seen.sql = sql;
          seen.values = values;
          return { first: async () => rows[0] };
        },
      }),
    };
  }

  it.each(cases)('requests the $name from the native keyed core registry only', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ data: { sql: item.sql, values: [...item.values] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const result = await (item.bridge as (db: never, ...rest: unknown[]) => Promise<unknown>)(
      keyedDb(seen, [...item.rows]) as never, ...item.args,
    );
    expect(result).toEqual(item.rows[0]);
    expect(server.requests).toHaveLength(1);
    const [url, init] = wireRequests(server)[0];
    expect(url).toBe(`${server.baseUrl}/api/v1/companies/${item.company || 'system'}/pos/owner-write`);
    expect(init.method).toBe('POST');
    expect(init.headers['x-erpx-context-company']).toBe(item.company || 'system');
    expect(JSON.parse(init.body)).toEqual({ company: item.company || 'system', kind: item.kind, values: [...item.values] });
    expect(seen.sql).toBe(item.sql);
    expect(seen.values).toEqual([...item.values]);
    expect(seen.sql).toMatch(/^SELECT /);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE|FOR NO KEY UPDATE|LOCK TABLE|pg_advisory|INSERT|UPDATE |DELETE|RETURNING|pms_sources|pms_properties/);
    expect(seen.sql!.match(/\?/g)?.length).toBe(item.values.length);
  });

  it.each(cases)('fails closed for $name when the native owner service is unconfigured', async (item) => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(
      (item.bridge as (db: never, ...rest: unknown[]) => Promise<unknown>)({} as never, ...item.args),
    ).rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps the retired keyed core literals out of the TS adapters', async () => {
    const { readFileSync } = await import('node:fs');
    for (const item of cases) {
      const source = readFileSync(new URL(`../../../modules/pos/server/src/adapters/${item.source}`, import.meta.url), 'utf8');
      // A lock-bearing settings read intentionally stays inline; compare the
      // complete literal rather than a substrings that it contains.
      const inline = item.kind === 'pos_core_keyed_settings'
        ? "one(db, 'SELECT * FROM pos_settings WHERE company_id=?', facts.companyId)"
        : item.sql;
      expect(source).not.toContain(inline);
      expect(source).toContain(item.bridge.name);
    }
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    expect(core).not.toContain('SELECT * FROM pos_settings WHERE company_id=? FOR UPDATE');
    expect(core).toContain('nativePosSettingsByCompanyLockStatement');
    const owner = readFileSync(new URL('../../../modules/pos/server/src/adapters/owner_writes.rs', import.meta.url), 'utf8');
    expect(owner).toContain('crate::adapters::core_keyed_reads::SETTINGS');
    expect(owner).toContain('crate::adapters::core_keyed_reads::RECEIPT_BY_ID');
    expect(owner).toContain('crate::adapters::core_keyed_reads::PREPARED_DAY_CLOSE');
    expect(owner).toContain('crate::adapters::core_keyed_reads::PENDING_REVERSAL_REQUEST');
    expect(owner).toContain('crate::adapters::core_keyed_reads::REVERSAL_BY_SALE');
  });
});
describe('native POS read-tail r34 attachment, image, startup and record statements', () => {
  type Seen = { sql?: string; values?: unknown[] };
  const r34Db = (seen: Seen, rows: unknown[] = [{ id: 'row' }]) => ({
    prepare: (sql: string) => ({
      bind: (...values: unknown[]) => {
        seen.sql = sql;
        seen.values = values;
        return {
          first: async (column?: string) => column
            ? (rows[0] as Record<string, unknown> | undefined)?.[column] ?? null
            : rows[0] ?? null,
          all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }),
          run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }),
        };
      },
    }),
  });
  const plan = (sql: string, values: unknown[]) => server.enqueueJson({ data: { sql, values } });
  const sent = () => {
    expect(server.requests).toHaveLength(1);
    const [item] = server.requests;
    return { url: item!.url, body: item!.json<{ company: string; kind: string; values: unknown[] }>() };
  };
  const ownerCases = [
    { kind: 'pos_attachment_owner_sale', sql: 'SELECT company_id,branch_id,NULL::text department_id,version FROM pos_sales WHERE id=? AND company_id=?' },
    { kind: 'pos_attachment_owner_refund', sql: 'SELECT company_id,branch_id,NULL::text department_id,version FROM pos_refunds WHERE id=? AND company_id=?' },
    { kind: 'pos_attachment_owner_shift', sql: 'SELECT company_id,branch_id,NULL::text department_id,version FROM pos_shifts WHERE id=? AND company_id=?' },
  ] as const;
  const guardCases = [
    { kind: 'pos_attachment_guard_sale', sql: 'EXISTS(SELECT 1 FROM pos_sales WHERE id=? AND company_id=? AND version=?)' },
    { kind: 'pos_attachment_guard_refund', sql: 'EXISTS(SELECT 1 FROM pos_refunds WHERE id=? AND company_id=? AND version=?)' },
    { kind: 'pos_attachment_guard_shift', sql: 'EXISTS(SELECT 1 FROM pos_shifts WHERE id=? AND company_id=? AND version=?)' },
  ] as const;
  const stepCases = [
    { kind: 'pos_attachment_version_step_sale', sql: 'UPDATE pos_sales SET version=version+1,updated_at=? WHERE id=? AND version=?' },
    { kind: 'pos_attachment_version_step_refund', sql: 'UPDATE pos_refunds SET version=version+1,updated_at=? WHERE id=? AND version=?' },
    { kind: 'pos_attachment_version_step_shift', sql: 'UPDATE pos_shifts SET version=version+1,updated_at=? WHERE id=? AND version=?' },
  ] as const;

  it.each(ownerCases)('reads the $kind owner row with byte parity and ordered binds', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    plan(item.sql, ['target', 'company']);
    const seen: Seen = {};
    const row = { company_id: 'company', branch_id: null, department_id: null, version: 3 };
    const result = await nativePosAttachmentOwnerStatement(r34Db(seen, [row]) as never, 'company', item.kind, 'target');
    expect(result).toEqual(row);
    const request = sent();
    expect(request.url).toBe('/api/v1/companies/company/pos/owner-write');
    expect(request.body).toEqual({ company: 'company', kind: item.kind, values: ['target', 'company'] });
    expect(seen.sql).toBe(item.sql);
    expect(seen.values).toEqual(['target', 'company']);
    expect(seen.sql!.match(/\?/g)?.length).toBe(2);
  });

  it.each(guardCases)('plans the $kind assertion with byte parity through assertionPlan', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    plan(item.sql, ['target', 'company', 2]);
    const db = r34Db({});
    const run = vi.fn(async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }));
    const withContext = vi.fn(() => ({ run }));
    workflow.assertionPlan.mockReturnValue({ withContext });
    const effect = nativePosAttachmentGuard(db as never, 'company', item.kind, 'command-1', 'attachment-owner-0', 'target', 2) as never;
    await (effect as { withContext: (context: unknown) => { run: () => Promise<unknown> } })
      .withContext({ db, companyId: 'company', now: 1 }).run();
    const request = sent();
    expect(request.body.kind).toBe(item.kind);
    expect(request.body.values).toEqual(['target', 'company', 2]);
    expect(workflow.assertionPlan).toHaveBeenCalledWith(db, 'command-1', 'attachment-owner-0', {
      sql: item.sql,
      values: ['target', 'company', 2],
    });
    expect(withContext).toHaveBeenCalledWith(expect.objectContaining({ db, companyId: 'company', key: 'command-1' }));
    expect(run).toHaveBeenCalledTimes(1);
  });

  it.each(stepCases)('executes the $kind version step on the caller unit', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    plan(item.sql, [9, 'target', 2]);
    const seen: Seen = {};
    const db = r34Db(seen);
    const effect = nativePosAttachmentVersionStep(item.kind, 9, 'target', 2) as never;
    await (effect as { withContext: (context: unknown) => { run: () => Promise<unknown> } })
      .withContext({ db, companyId: 'company', now: 9 }).run();
    const request = sent();
    expect(request.body.kind).toBe(item.kind);
    expect(request.body.values).toEqual([9, 'target', 2]);
    expect(seen.sql).toBe(item.sql);
    expect(seen.values).toEqual([9, 'target', 2]);
  });

  it('leases the package obligation sources through the native lock kind', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'LOCK TABLE pos_sales,pos_registers,pos_settings,pos_shifts,pos_cash_movements,pos_lines,pos_fulfillments,pos_reservations,pos_stock_moves,pos_payments,pos_refunds,pos_refund_payments,pos_jobs,pos_stripe_events,pos_settlements,pos_connections,pos_day_closes,pos_room_charge_reversals,pos_room_charge_reversal_requests,pos_postings IN SHARE MODE';
    plan(sql, []);
    const seen: Seen = {};
    await (await nativePosPackageObligationLock(r34Db(seen) as never, 'company')).run();
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_lock_package_obligation_sources', values: [] });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual([]);
  });

  it('reads the product-image source image from the owner registry', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = "SELECT jsonb_build_object('image',to_jsonb(image),'catalog',to_jsonb(catalog),\n 'registers',(SELECT jsonb_agg(jsonb_build_object('selection',to_jsonb(selection),'register',to_jsonb(register_row)) ORDER BY selection.register_id)\n FROM pos_register_catalog selection JOIN pos_registers register_row ON register_row.id=selection.register_id\n WHERE selection.product_id=image.product_id AND register_row.company_id=image.company_id))::text image\n FROM pos_product_images image LEFT JOIN pos_catalog catalog ON catalog.product_id=image.product_id AND catalog.company_id=image.company_id\n WHERE image.id=? AND image.company_id=?";
    plan(sql, ['image-1', 'company']);
    const seen: Seen = {};
    const result = await nativePosProductImageReadStatement(r34Db(seen, [{ image: '{"image":{}}' }]) as never, 'company', 'image-1');
    expect(result).toBe('{"image":{}}');
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_read_product_image', values: ['image-1', 'company'] });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(['image-1', 'company']);
  });

  it('leases the product-image source relations through the native lock kind', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'LOCK TABLE pos_product_images,pos_catalog,pos_register_catalog,pos_registers IN SHARE ROW EXCLUSIVE MODE';
    plan(sql, []);
    const seen: Seen = {};
    await (await nativePosProductImageLock(r34Db(seen) as never, 'company')).run();
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_lock_product_image_read', values: [] });
    expect(seen.sql).toBe(sql);
  });

  it('reads the startup source-state image with 13 Company binds', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const { readFileSync } = await import('node:fs');
    const registry = readFileSync(new URL('../../../modules/pos/server/src/adapters/read_tail_r34_reads.rs', import.meta.url), 'utf8');
    const sql = registry.match(/STARTUP_SOURCE_STATE => \{\n            "(.*)"\n        \}/)![1]!.replaceAll('\\n', '\n');
    const values = Array.from({ length: 13 }, () => 'company');
    plan(sql, values);
    const seen: Seen = {};
    const result = await nativePosStartupSourceStateStatement(r34Db(seen, [{ economics: true, image: '{}' }]) as never, 'company');
    expect(result).toEqual({ economics: true, image: '{}' });
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_read_startup_source_state', values });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
    expect(seen.sql!.match(/\?/g)?.length).toBe(13);
  });

  it('keeps the POS record-source row lease as a native FOR SHARE lock', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT id FROM pos_sales WHERE id=? AND company_id=? FOR SHARE';
    plan(sql, ['sale-1', 'company']);
    const seen: Seen = {};
    await (await nativePosRecordSourceSaleLock(r34Db(seen) as never, 'company', 'sale-1')).run();
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_lock_record_source_sale', values: ['sale-1', 'company'] });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(['sale-1', 'company']);
    expect(seen.sql).toContain('FOR SHARE');
  });

  it('reads the POS record-source sale row with byte parity and ordered binds', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const { readFileSync } = await import('node:fs');
    const registry = readFileSync(new URL('../../../modules/pos/server/src/adapters/read_tail_r34_reads.rs', import.meta.url), 'utf8');
    const sql = registry.match(/RECORD_SOURCE_SALE_READ => \{\n            "(.*)"\n        \}/)![1]!.replaceAll('\\n', '\n');
    const values = ['sale-1', 'company', 'branch-1', 'branch-2', 'dept-1', 'dept-2', 'assignment-1', 'user-1', 'role-1'];
    plan(sql, values);
    const seen: Seen = {};
    const row = { id: 'sale-1', company_id: 'company', branch_id: 'branch-1', department_id: null, version: 3, title: 'POS-1', status: 'open' };
    const result = await nativePosRecordSourceSaleReadStatement(r34Db(seen, [row]) as never, 'company', {
      id: 'sale-1', company: 'company', branch: 'branch-1', branch2: 'branch-2',
      department: 'dept-1', department2: 'dept-2', assignmentId: 'assignment-1', userId: 'user-1', role: 'role-1',
    });
    expect(result).toEqual(row);
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_read_record_source_sale', values });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
    expect(seen.sql!.match(/\?/g)?.length).toBe(9);
  });

  it('plans the POS record-source sale guard assertion with byte parity through assertionPlan', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const { readFileSync } = await import('node:fs');
    const registry = readFileSync(new URL('../../../modules/pos/server/src/adapters/read_tail_r34_reads.rs', import.meta.url), 'utf8');
    const sql = registry.match(/RECORD_SOURCE_SALE_GUARD => \{\n            "(.*)"\n        \}/)![1]!.replaceAll('\\n', '\n');
    const values = ['sale-1', 'company', 3, 'branch-1', 'branch-2', 'dept-1', 'dept-2', 'assignment-1', 'user-1', 'role-1'];
    plan(sql, values);
    const db = r34Db({});
    const run = vi.fn(async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }));
    const withContext = vi.fn(() => ({ run }));
    workflow.assertionPlan.mockReturnValue({ withContext });
    const effect = nativePosRecordSourceSaleGuard(db as never, 'company', 'command-1', 'source-record', {
      id: 'sale-1', company: 'company', version: 3, branch: 'branch-1', branch2: 'branch-2',
      department: 'dept-1', department2: 'dept-2', assignmentId: 'assignment-1', userId: 'user-1', role: 'role-1',
    }) as never;
    await (effect as { withContext: (context: unknown) => { run: () => Promise<unknown> } })
      .withContext({ db, companyId: 'company', now: 1 }).run();
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_record_source_sale_guard', values });
    expect(workflow.assertionPlan).toHaveBeenCalledWith(db, 'command-1', 'source-record', { sql, values });
    expect(withContext).toHaveBeenCalledWith(expect.objectContaining({ db, companyId: 'company', key: 'command-1' }));
    expect(run).toHaveBeenCalledTimes(1);
    expect(sql.match(/\?/g)?.length).toBe(10);
  });

  it('reads the POS metric-history scope probe with byte parity and retired bind order', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const { readFileSync } = await import('node:fs');
    const { createHash } = await import('node:crypto');
    const registry = readFileSync(new URL('../../../modules/pos/server/src/adapters/read_tail_r34_reads.rs', import.meta.url), 'utf8');
    const sql = registry.match(/METRIC_HISTORY_SCOPE => \{\n            "(.*)"\n        \}/)![1]!.replaceAll('\\n', '\n');
    const values = ['assignment-1', 'user-1', 'role-1', 'company', 'branch-1', 'dept-1'];
    plan(sql, values);
    const seen: Seen = {};
    const result = await nativePosMetricHistoryScopeStatement(r34Db(seen, [{ allowed: true }]) as never, {
      assignmentId: 'assignment-1', userId: 'user-1', role: 'role-1',
      companyId: 'company', branchId: 'branch-1', departmentId: 'dept-1',
    });
    expect(result).toEqual({ allowed: true });
    expect(sent().body).toEqual({ company: 'company', kind: 'pos_read_metric_history_scope', values });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(values);
    expect(seen.sql!.match(/\?/g)?.length).toBe(6);
    expect(createHash('sha256').update(sql).digest('hex')).toBe('9091b808ebc55f5874363637c1676d12678c79bcaad5811f98f2b90d6e882142');
    const metric = readFileSync(new URL('../../../modules/pos/server/src/adapters/metric-purchases.ts', import.meta.url), 'utf8');
    expect(metric).not.toContain('assignmentReadSql');
    expect(metric).not.toContain('posScopeHeadSql');
    expect(metric).toContain('nativePosMetricHistoryScopeStatement<{ allowed: boolean }>(database, actor)');
    expect(metric).toContain('mode === "disabled" ||');
  });

  it('sends the branch startup-entry auto kind with typed deployment facts as planner-only trailing values', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT a.id FROM assignments a';
    const binds = ['company', 'branch-1', 'assignment-1', 'user-1', 'role-1', 2,
      'assignment-1', 'user-1', 'role-1', 'assignment-1', 'user-1', 'role-1'];
    plan(sql, binds);
    const seen: Seen = {};
    const row = { id: 'assignment-1' };
    const result = await nativePosStartupEntryAutoStatement(r34Db(seen, [row]) as never, {
      companyId: 'company', branchId: 'branch-1', assignmentId: 'assignment-1', userId: 'user-1',
      role: 'role-1', assignmentVersion: 2,
      permissionArgs: ['assignment-1', 'user-1', 'role-1', 'assignment-1', 'user-1', 'role-1'],
      deployment: { production: false, engineering: null },
    });
    expect(result).toEqual(row);
    expect(sent().body).toEqual({
      company: 'company', kind: 'pos_read_startup_entry_auto_branch',
      values: [...binds, false, null],
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(binds);
  });

  it('sends the non-branch startup-entry auto kind with production and engineering attestation facts', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'SELECT a.id FROM assignments a';
    const permissions = Array.from({ length: 5 }, () => ['assignment-1', 'user-1', 'role-1']).flat();
    const binds = ['company', null, 'assignment-1', 'user-1', 'role-1', 3, ...permissions];
    const engineering = {
      run: '0123456789ab', sourceFingerprint: 'f'.repeat(64),
      softwareVersion: `release-${'f'.repeat(64)}`, fileManifestSha256: 'e'.repeat(64),
      nativeRoster: null,
    };
    plan(sql, binds);
    const seen: Seen = {};
    const row = { id: 'assignment-1' };
    const result = await nativePosStartupEntryAutoStatement(r34Db(seen, [row]) as never, {
      companyId: 'company', branchId: null, assignmentId: 'assignment-1', userId: 'user-1',
      role: 'role-1', assignmentVersion: 3, permissionArgs: permissions,
      deployment: { production: true, engineering },
    });
    expect(result).toEqual(row);
    expect(sent().body).toEqual({
      company: 'company', kind: 'pos_read_startup_entry_auto_nonbranch',
      values: [...binds, true, engineering],
    });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(binds);
    expect(binds).toHaveLength(21);
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosAttachmentOwnerStatement(r34Db({}) as never, 'company', 'pos_attachment_owner_sale', 'target'))
      .rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    await expect(nativePosStartupSourceStateStatement(r34Db({}) as never, 'company'))
      .rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    await expect(nativePosMetricHistoryScopeStatement({} as never, {
      assignmentId: 'assignment-1', userId: 'user-1', role: 'role-1',
      companyId: 'company', branchId: 'branch-1', departmentId: 'dept-1',
    })).rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    expect(server.requests).toHaveLength(0);
  });

  it('leaves no retired SQL literal in the five rewired TypeScript adapters', async () => {
    const { readFileSync } = await import('node:fs');
    const adapter = (name: string) => readFileSync(new URL(`../../../modules/pos/server/src/adapters/${name}`, import.meta.url), 'utf8');
    const attach = adapter('attachments-finance-facts.ts');
    expect(attach).not.toContain('SELECT company_id,branch_id');
    expect(attach).not.toContain('EXISTS(SELECT 1 FROM');
    expect(attach).not.toContain('UPDATE ');
    expect(attach).toContain('nativePosAttachmentGuard');
    expect(attach).toContain('nativePosAttachmentOwnerStatement');
    expect(attach).toContain('nativePosAttachmentVersionStep');
    const image = adapter('product-image-read.ts');
    expect(image).not.toContain('jsonb_build_object');
    expect(image).not.toContain('LOCK TABLE');
    expect(image).toContain('nativePosProductImageReadStatement');
    expect(image).toContain('nativePosProductImageLock');
    const startup = adapter('startup-sources.ts');
    expect(startup).not.toMatch(/\bSELECT\b/);
    expect(startup).toContain('nativePosStartupSourceStateStatement');
    expect(startup).toContain("nativePosLockContract('pos_lock_startup_sources',database)");
    expect(startup).not.toContain('LOCK TABLE');
    const pkg = adapter('package-obligations.ts');
    expect(pkg).not.toContain('LOCK TABLE');
    expect(pkg).toContain('nativePosPackageObligationLock');
    const records = adapter('records-source-facts.ts');
    expect(records).not.toContain('FOR SHARE');
    expect(records).not.toContain('nativePosRecordSourceSaleLock');
    expect(records).not.toContain('nativePosRecordSourceSaleReadStatement');
    expect(records).not.toContain('nativePosRecordSourceSaleGuard');
    expect(records).not.toContain('${assignmentReadSql("s", d.permission)');
    const recordsConsumer = readFileSync(new URL('../../../modules/records/server/src/adapters/source-record-policy.ts', import.meta.url), 'utf8');
    expect(recordsConsumer).not.toContain('FOR SHARE');
    expect(recordsConsumer).toContain('nativePosRecordSourceSaleLock');
    expect(recordsConsumer).toContain('nativePosRecordSourceSaleReadStatement');
    expect(recordsConsumer).toContain('nativePosRecordSourceSaleGuard');
  });

  it('mounts all 43 kinds in the Rust registry and the owner allow-list', async () => {
    const { readFileSync } = await import('node:fs');
    const registry = readFileSync(new URL('../../../modules/pos/server/src/adapters/read_tail_r34_reads.rs', import.meta.url), 'utf8');
    const owner = readFileSync(new URL('../../../modules/pos/server/src/adapters/owner_writes.rs', import.meta.url), 'utf8');
    const kinds = (text: string) => {
      const start = text.indexOf('pub const KINDS: &[&str] = &[');
      return text.slice(start, text.indexOf('];', start));
    };
    for (const item of [...ownerCases, ...guardCases, ...stepCases])
      expect(registry).toContain(`"${item.sql}"`);
    expect(registry).toContain('pub const KINDS: &[&str] = &[');
    expect(registry).toContain('assert_eq!(KINDS.len(), 43)');
    for (const kind of ['"pos_read_startup_entry_isolated_auto_branch"', '"pos_read_startup_entry_isolated_auto_nonbranch"'])
      expect(registry).toContain(kind);
    for (const token of ['STARTUP_ENTRY_ISOLATED_AUTO_BRANCH,', 'STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH,'])
      expect(kinds(registry)).toContain(token);
    expect(owner).toContain('assert_eq!(KINDS.len(), 283)');
    expect(owner).toContain('assert_eq!(crate::adapters::read_tail_r34_reads::KINDS.len(), 43)');
    expect(owner).toContain('crate::adapters::read_tail_r34_reads::supported(kind)');
    for (const token of [
      'crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_BRANCH,',
      'crate::adapters::read_tail_r34_reads::STARTUP_ENTRY_ISOLATED_AUTO_NONBRANCH,',
      'CORE_APPROVEACCOUNTING_560,',
      'CORE_WRITEPOSTABLE_561,',
      'CORE_READPOSTABLEBYNAME_562,',
    ])
      expect(kinds(owner)).toContain(token);
    for (const kind of ['"core_approveaccounting_560"', '"core_writepostable_561"', '"core_readpostablebyname_562"'])
      expect(owner).toContain(kind);
    expect(registry).toContain('LOCK TABLE pos_sales,pos_registers');
    expect(registry).toContain('FOR SHARE');
  });
});
describe('native POS synchronous lock plans (r34 fixed leases)', () => {
  type Seen = { sql?: string; values?: unknown[] };
  const lockDb = (seen: Seen) => ({
    prepare: (sql: string) => ({
      bind: (...values: unknown[]) => {
        seen.sql = sql;
        seen.values = values;
        return {
          first: async () => null,
          all: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
          run: async () => ({ results: [], success: true, meta: { changes: 0, duration: 0 } }),
        };
      },
    }),
  });
  const cases = [
    { kind: 'pos_lock_attachment_read_sources', sql: 'LOCK TABLE pos_sales,pos_refunds,pos_shifts IN SHARE ROW EXCLUSIVE MODE' },
    { kind: 'pos_lock_commerce_attachment_sources', sql: 'LOCK TABLE pos_catalog,pos_register_catalog,pos_registers IN SHARE ROW EXCLUSIVE MODE' },
    { kind: 'pos_lock_finance_record_sources', sql: 'LOCK TABLE pos_sales,pos_postings,pos_settlements,pos_payments IN SHARE ROW EXCLUSIVE MODE' },
    { kind: 'pos_lock_initial_physical_stock_accounting', sql: 'LOCK TABLE pos_settings,pos_registers,pos_receipts,pos_audit IN SHARE MODE' },
    { kind: 'pos_lock_startup_sources', sql: 'LOCK TABLE pos_settings,pos_registers,pos_catalog,pos_register_catalog,pos_sales,pos_shifts,pos_payments,pos_refunds,pos_postings IN SHARE MODE' },
  ] as const;

  it.each(cases)('prepares $kind synchronously on the caller unit', ({ kind, sql }) => {
    const seen: Seen = {};
    const statement = nativePosLock(kind, lockDb(seen) as never) as { __nativeWrite?: boolean };
    expect(statement.__nativeWrite).toBeUndefined();
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual([]);
    expect(server.requests).toHaveLength(0);
  });

  it('keeps the five rewired helper shapes and exact lease bytes', () => {
    const helpers = [
      { run: (db: never) => posAttachmentReadSourceLocks(db), kind: 'pos_lock_attachment_read_sources', array: false },
      { run: (db: never) => commerceAttachmentPosSourceLocks(db), kind: 'pos_lock_commerce_attachment_sources', array: false },
      { run: (db: never) => posFinanceRecordSourceReadLocks(db), kind: 'pos_lock_finance_record_sources', array: false },
      { run: (db: never) => posInitialPhysicalStockAccountingLocks(db), kind: 'pos_lock_initial_physical_stock_accounting', array: true },
      { run: (db: never) => posStartupSourceReadLocks(db), kind: 'pos_lock_startup_sources', array: true },
    ] as const;
    for (const helper of helpers) {
      const seen: Seen = {};
      const value = helper.run(lockDb(seen) as never) as unknown;
      const statements = helper.array ? value as unknown[] : [value];
      expect(statements).toHaveLength(1);
      expect(seen.sql).toBe(cases.find(item => item.kind === helper.kind)!.sql);
      expect(seen.values).toEqual([]);
    }
  });

  it('fails closed for unknown kinds, caller SQL and mismatched binds', () => {
    const db = lockDb({}) as never;
    const rejects = (run: () => unknown) => {
      try { run(); } catch (error) {
        expect(error).toMatchObject({ status: 503, code: 'POS_LOCK_PLAN_UNAVAILABLE' });
        return;
      }
      throw new Error('lock plan must fail closed');
    };
    rejects(() => nativePosLock('SELECT 1', db));
    rejects(() => nativePosLock('pos_lock_unknown', db));
    rejects(() => nativePosLock('pos_lock_attachment_read_sources', db, ['extra']));
  });

  it('keeps all five retired LOCK TABLE literals out of the TypeScript adapters', async () => {
    const { readFileSync } = await import('node:fs');
    const adapter = (name: string) => readFileSync(new URL(`../../../modules/pos/server/src/adapters/${name}`, import.meta.url), 'utf8');
    for (const name of ['attachment-read-sources.ts', 'commerce-attachment-sources.ts', 'finance-record-sources.ts', 'initial-physical-stock-sources.ts', 'startup-sources.ts']) {
      const source = adapter(name);
      expect(source).not.toContain('LOCK TABLE');
      expect(source).toMatch(/nativePosLock(Contract)?\(/);
    }
    const plans = JSON.parse(adapter('pos-lock-plans.json')) as Record<string, string>;
    expect(Object.keys(plans).sort()).toEqual(cases.map(item => item.kind).sort());
    for (const item of cases) expect(plans[item.kind]).toBe(item.sql);
    expect(adapter('native_pos_lock_sql.rs')).toContain('include_str!("pos-lock-plans.json")');
    expect(adapter('native_pos_lock_sql.rs')).toContain('assert_eq!(plans.len(), 5)');
  });
});

describe('POS workspace reads stay on the main-owner Holding transport', () => {
  it('issues exactly the four fail-closed kinds with actor-bound Company and no SQL', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/native-pos-registers-statement.ts', import.meta.url), 'utf8');
    expect(source).toContain("from '@erpx/collaboration-server/public/native/native-notification-statement'");
    expect(source).not.toContain('native-owner-write');
    for (const kind of ['pos_registers', 'pos_sale', 'pos_registers_front', 'pos_settings']) {
      expect(source.match(new RegExp(`kind: '${kind}'`, 'g'))).toHaveLength(1);
    }
    expect(source.match(/companyId: actor\.companyId/g)).toHaveLength(4);
    expect(source.match(/userId: actor\.userId/g)).toHaveLength(4);
    expect(source).not.toMatch(/\b(SELECT|INSERT INTO|UPDATE pos_|DELETE FROM)\b/);
  });

  it('routes the four workspace reads through the registers helpers with the hydrated actor', async () => {
    const { readFileSync } = await import('node:fs');
    const source = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos.ts', import.meta.url), 'utf8');
    expect(source).toContain('nativePosRegistersStatement(db, actor)');
    expect(source).toContain('nativePosSaleStatement(db, actor, facts.saleId)');
    expect(source).toContain('nativePosSettingsStatement(db, actor)');
    expect(source).toContain('nativePosRegistersFrontStatement(db, actor)');
  });
});
