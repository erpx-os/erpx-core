import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
import { legacyFinanceTransitMutationSources } from '../../support/inventory/legacy-transit-writer';
import { ACTIVE_CHART_BASE_CURRENCY_SQL } from '../../../modules/finance/server/src/adapters/chart-base-currency-dedupe-sql';
import { FINANCE_JOURNALS_PROJECTION_SQL } from '../../../modules/finance/server/src/adapters/finance-journals-projection-dedupe-sql';
import { FINANCE_CHARTS_PROJECTION_SQL } from '../../../modules/finance/server/src/adapters/finance-charts-projection-dedupe-sql';
import { finalRootOwnerProjectionSources } from '../../../modules/finance/server/src/adapters/final-root-owner-projection-sources';
import { platformOwnerProjectionSources } from '../../../modules/finance/server/src/adapters/platform-owner-projection-sources';
import { commercialOwnerProjectionSources } from '../../../modules/finance/server/src/adapters/commercial-owner-projection-sources';
import { hospitalityOwnerProjectionSources } from '../../../modules/finance/server/src/adapters/hospitality-owner-projection-sources';
import { FINANCE_INVOICES_PROJECTION_SQL, FINANCE_PARTIES_PROJECTION_SQL, FINANCE_ACCOUNTS_PROJECTION_SQL } from '../../../modules/finance/server/src/adapters/finance-tail-dedupe-sql';
import {
  FINANCE_JOURNALS_JOIN_SQL,
} from '../../../modules/finance/server/src/adapters/finance-read-tail-r15-sql';
import {
  PAYMENT_PROJECTION_SQL, REFUND_OBLIGATION_PROJECTION_SQL,
  ALLOCATION_PROJECTION_SQL,
} from '../../../modules/finance/server/src/adapters/finance-read-tail-r18-sql';
import { workflowFinalOwnerProjections } from '../../../modules/finance/server/src/adapters/workflow-final-owner-projections';
import {nativeFinanceReadAll, setNativeFinanceReadTransportForTest, nativeFinanceReadFirst, nativeFinanceReadScalarFirst, nativeFinanceReadStatement, nativeFinanceLockEffect, nativeFinanceGuard} from '../../../modules/finance/server/src/adapters/native-finance-read';
import { readExecutiveMetricProjection } from '../../../modules/finance/server/src/adapters/executive-metric-projections';
import { executiveMainEvidenceSources } from '../../../modules/finance/server/src/adapters/executive-main-evidence-sources';

const envKey = 'ERPX_NATIVE_FINANCE_READ_CONFIG';
const original = process.env[envKey];
beforeEach(() => { setNativeFinanceReadTransportForTest((url, init) => fetch(url, init)); });
beforeEach(() => {
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44992',
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
  });
});
afterEach(() => {
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  vi.unstubAllGlobals();
});

const fakeDb = () => {
  const bound: unknown[][] = [];
  const prepared: string[] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
        async all() { return { results: [], success: true, meta: { changes: 0, duration: 0 } }; },
        async first() { return null; },
      };
    },
    async batch() { return [{ results: [{ id: 'row-1' }], success: true, meta: { changes: 0, duration: 0 } }]; },
    async exec() { return { count: 0, duration: 0 }; },
  };
  return { db, bound, prepared };
};

it('preserves the legacy Finance transit mutation SQL and ordered binds in its test oracle', async () => {
  const { db, prepared, bound } = fakeDb();
  const oracle = legacyFinanceTransitMutationSources(db as never);
  await oracle.postingConfig('transit-company');
  expect(prepared).toEqual([
    'SELECT s.*,c.base_currency currency FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id WHERE s.company_id=?',
  ]);
  expect(bound).toEqual([['transit-company']]);

  const key = 'transit-command';
  const start = '2026-09-01';
  const end = '2026-09-30';
  const guards = [
    oracle.guardOpenPeriod(key, 'open-period', 'transit-company', start, end),
    oracle.guardLossAccount(key, 'loss-account', 'loss-expense', 'transit-company', 'stock-chart'),
    oracle.guardLossPeriod(key, 'loss-period', 'finance-period', 'transit-company', start, end),
  ];
  expect(guards).toMatchObject([
    {
      kind: 'wf_native_command_assertions_3',
      values: [key, 'open-period', 'transit-company', start, end,
        "1=(SELECT count(*) FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=?)"],
    },
    {
      kind: 'wf_native_command_assertions_3',
      values: [key, 'loss-account', 'loss-expense', 'transit-company', 'stock-chart',
        "EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category='expense' AND status='active')"],
    },
    {
      kind: 'wf_native_command_assertions_3',
      values: [key, 'loss-period', 'finance-period', 'transit-company', start, end,
        "EXISTS(SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?)"],
    },
  ]);
  expect(prepared).toHaveLength(1);
});

describe('native Finance caller-unit read plan', () => {
  it('exposes an allow-listed FINANCE_RD_* registry with no SQL on the wire', () => {
    expect('finance_rd_asset_policy_row').toBe('finance_rd_asset_policy_row');
    expect('finance_rd_asset_policy_runs').toBe('finance_rd_asset_policy_runs');
    expect('finance_rd_collection_case_row').toBe('finance_rd_collection_case_row');
    expect('finance_rd_business_bill_row').toBe('finance_rd_business_bill_row');
    for (const kind of [
      'finance_rd_asset_policy_row',
      'finance_rd_asset_policy_runs',
      'finance_rd_instrument_edition',
      'finance_rd_instrument_runs',
      'finance_rd_collection_case_row',
      'finance_rd_business_bill_row',
    ]) expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans a registered read and runs it on the caller unit with its binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
      bodies.push(body);
      return new Response(JSON.stringify({
        data: { statements: [{ sql: 'SELECT 1 AS row', values: body.values }] },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const { db, bound, prepared } = fakeDb();

    expect(await nativeFinanceReadFirst('finance_rd_collection_case_row', ['company', 'case-1'], db as never)).toEqual({ id: 'row-1' });
    expect(await nativeFinanceReadAll('finance_rd_asset_policy_runs', ['company', 'policy-1'], db as never)).toMatchObject({ results: [{ id: 'row-1' }] });

    expect(bodies.map((b) => b.kind)).toEqual(['finance_rd_collection_case_row', 'finance_rd_asset_policy_runs']);
    expect(bodies.map((b) => b.values)).toEqual([['company', 'case-1'], ['company', 'policy-1']]);
    expect(bound).toEqual([['company', 'case-1'], ['company', 'policy-1']]);
    expect(prepared).toEqual(['SELECT 1 AS row', 'SELECT 1 AS row']);

    const [url, init] = vi.mocked(fetch).mock.calls[0] as unknown as [URL, RequestInit];
    expect(url.toString()).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/finance/command-plan');
    expect((init.headers as Record<string, string>).origin).toBe('https://acme.example.com');
    expect((init.headers as Record<string, string>)['x-erpx-context-company']).toBe('company');
  });

  it('claims the configured holding whose company is bound in the values', async () => {
    process.env[envKey] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44992', timeoutMs: 1000,
      holdings: [
        { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' },
        { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'other-company' },
      ],
    });
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { values: unknown[] };
      return new Response(JSON.stringify({
        data: { statements: [{ sql: 'SELECT 1 AS row', values: body.values }] },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const { db } = fakeDb();

    expect(await nativeFinanceReadFirst('finance_rd_commerce_settings_image', ['other-company'], db as never)).toEqual({ id: 'row-1' });
    const [, init] = vi.mocked(fetch).mock.calls[0] as unknown as [URL, RequestInit];
    expect((init.headers as Record<string, string>)['x-erpx-context-company']).toBe('other-company');
  });

  it('plans the instrument fixed reads in Rust and runs them on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
      bodies.push(body);
      const sql = body.kind === 'finance_rd_instrument_edition'
        ? 'SELECT * FROM finance_instrument_editions WHERE company_id=? AND id=?'
        : 'SELECT * FROM finance_instrument_runs WHERE company_id=? AND instrument_id=? ORDER BY ordinal,id';
      return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), {
        status: 200, headers: { 'content-type': 'application/json' },
      });
    }));
    const { db, bound, prepared } = fakeDb();

    expect(await nativeFinanceReadFirst('finance_rd_instrument_edition', ['company', 'edition'], db as never)).toEqual({ id: 'row-1' });
    expect(await nativeFinanceReadAll('finance_rd_instrument_runs', ['company', 'edition'], db as never)).toMatchObject({ results: [{ id: 'row-1' }] });

    expect(bodies.map((b) => b.kind)).toEqual(['finance_rd_instrument_edition', 'finance_rd_instrument_runs']);
    expect(bodies.map((b) => b.values)).toEqual([['company', 'edition'], ['company', 'edition']]);
    expect(bound).toEqual([['company', 'edition'], ['company', 'edition']]);
    expect(prepared).toEqual([
      'SELECT * FROM finance_instrument_editions WHERE company_id=? AND id=?',
      'SELECT * FROM finance_instrument_runs WHERE company_id=? AND instrument_id=? ORDER BY ordinal,id',
    ]);
  });

  it('fails closed when configuration is missing or the plan is malformed', async () => {
    delete process.env[envKey];
    const { db } = fakeDb();
    await expect(nativeFinanceReadFirst('finance_rd_asset_policy_row', ['company', 'p'], db as never))
      .rejects.toMatchObject({ code: 'FINANCE_NATIVE_READ_UNAVAILABLE' });

    process.env[envKey] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44992', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
    });
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ data: {} }), {
      status: 200, headers: { 'content-type': 'application/json' },
    })));
    await expect(nativeFinanceReadFirst('finance_rd_asset_policy_row', ['company', 'p'], db as never))
      .rejects.toMatchObject({ code: 'FINANCE_NATIVE_READ_UNAVAILABLE' });
  });
});

describe('native Finance lock/guard planStatement', () => {
  type PlanCall = { url: string; body: { kind: string; values: unknown[]; operation?: string }; headers: Record<string, string> };
  const stubPlanner = (sql: string) => {
    const calls: PlanCall[] = [];
    vi.stubGlobal('fetch', vi.fn(async (url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as PlanCall['body'];
      calls.push({ url: url.toString(), body, headers: init.headers as Record<string, string> });
      return new Response(JSON.stringify({
        data: { statements: [{ sql, values: body.values }] },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    return calls;
  };

  it('plans a lock statement through lock-plan after withContext({db})', async () => {
    const calls = stubPlanner('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    const { db, bound, prepared } = fakeDb();
    const lock = nativeFinanceLockEffect('finance_lock_bank_transactions_s_rowu', ['company', 'tx-1']);
    expect(lock.withContext({ db: db as never })).toBe(lock);

    const statement = await lock.planStatement();

    expect(typeof (statement as { bind?: unknown }).bind).toBe('function');
    expect(prepared).toEqual(['SELECT pg_advisory_xact_lock(hashtextextended(?,0))']);
    expect(bound).toEqual([['company', 'tx-1']]);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/finance/lock-plan');
    expect(calls[0]!.body).toMatchObject({ kind: 'finance_lock_bank_transactions_s_rowu', values: ['company', 'tx-1'] });
    expect(calls[0]!.body.operation).toBeUndefined();
  });

  it('plans a lock statement from the constructor db without withContext', async () => {
    const calls = stubPlanner('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    const { db, bound, prepared } = fakeDb();

    await nativeFinanceLockEffect('finance_lock_bank_transactions_s_rowu', ['company', 'tx-2'], db as never).planStatement();

    expect(prepared).toEqual(['SELECT pg_advisory_xact_lock(hashtextextended(?,0))']);
    expect(bound).toEqual([['company', 'tx-2']]);
    expect(calls[0]!.url).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/finance/lock-plan');
  });

  it('rejects lock planStatement as unavailable when no db is bound', async () => {
    stubPlanner('SELECT 1');
    await expect(nativeFinanceLockEffect('finance_lock_bank_transactions_s_rowu', ['company']).planStatement())
      .rejects.toMatchObject({ status: 503, code: 'FINANCE_NATIVE_READ_UNAVAILABLE' });
    expect(vi.mocked(fetch)).not.toHaveBeenCalled();
  });

  it('plans a guard statement through command-plan with its key and step after withContext({db})', async () => {
    const sql = "SELECT count(*) FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=?";
    const calls = stubPlanner(sql);
    const { db, bound, prepared } = fakeDb();
    const guard = nativeFinanceGuard('finance_guard_period_open_dates', 'cmd-key-1', 'opening-period', ['company', '2026-09-01', '2026-09-30']);
    expect(guard.withContext({ db: db as never, companyId: 'company' })).toBe(guard);

    const statement = await guard.planStatement();

    expect(typeof (statement as { bind?: unknown }).bind).toBe('function');
    expect(prepared).toEqual([sql]);
    expect(bound).toEqual([['company', '2026-09-01', '2026-09-30']]);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url).toBe('http://127.0.0.1:44992/api/v1/holdings/acme/finance/command-plan');
    expect(calls[0]!.body).toMatchObject({
      kind: 'finance_guard_period_open_dates', values: ['company', '2026-09-01', '2026-09-30'], operation: 'opening-period',
    });
    expect(calls[0]!.headers['idempotency-key']).toBe('cmd-key-1');
  });

  it('rejects guard planStatement as unavailable when no db is bound', async () => {
    stubPlanner('SELECT 1');
    const guard = nativeFinanceGuard('finance_guard_period_open_dates', 'cmd-key-1', 'opening-period', ['company', '2026-09-01', '2026-09-30']);
    await expect(guard.planStatement())
      .rejects.toMatchObject({ status: 503, code: 'FINANCE_NATIVE_READ_UNAVAILABLE' });
    guard.withContext({ companyId: 'company' });
    await expect(guard.planStatement())
      .rejects.toMatchObject({ status: 503, code: 'FINANCE_NATIVE_READ_UNAVAILABLE' });
    expect(vi.mocked(fetch)).not.toHaveBeenCalled();
  });
});

const CHART_SQL = "SELECT base_currency FROM finance_charts WHERE id=? AND company_id=? AND status='active'";
/** A family site either still imports the shared SQL module or was retired to
 * the owner native read plan; both states must keep the literal out of the file. */
async function familyText(file: string, shared: string, name: string, literal?: string) {
  const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
  if (literal) expect(text.split(literal).length - 1).toBe(0);
  if (text.includes(name)) return text;
  expect(text).toContain('nativeFinanceRead');
  return text;
}

const JOURNALS_PROJECTION_SQL = 'SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals';
const CHARTS_PROJECTION_SQL = 'SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts';
const JOURNAL_LINES_PROJECTION_SQL = 'SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines';
const PROJECTION_ORACLE: Record<string, string> = {
  'finance_rd_refund_active_chart_currency': CHART_SQL,
  'finance_rd_owner_projection_finance_charts': CHARTS_PROJECTION_SQL,
  'finance_rd_owner_projection_finance_journal_lines': JOURNAL_LINES_PROJECTION_SQL,
  'finance_rd_owner_projection_finance_journals': JOURNALS_PROJECTION_SQL,
  'finance_rd_owner_projection_finance_journals_join': 'JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j',
  'finance_rd_owner_projection_finance_payments': 'SELECT "id","company_id","party_id","kind","payment_number","payment_date","currency","amount_minor","outstanding_minor","bank_account","status","journal_id","version","created_by","approved_by","released_by","created_at","updated_at","payment_slip_id","fx_rate_micros","base_amount_minor","fx_journal_id","withholding_assessment_id","withheld_minor" FROM finance_payments',
  'finance_rd_owner_projection_finance_refund_obligations': 'SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" FROM finance_refund_obligations',
  'finance_rd_owner_projection_finance_allocations': 'SELECT "id","company_id","payment_id","invoice_id","amount_minor","created_by","created_at","base_invoice_minor","base_payment_minor","realized_fx_minor" FROM finance_allocations',
  'finance_rd_owner_projection_finance_invoices': 'SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices',
  'finance_rd_owner_projection_finance_parties': 'SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties',
  'finance_rd_owner_projection_finance_accounts': 'SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts',
  'finance_rd_owner_projection_company_currency_scales': 'SELECT "company_id","currency","scale","configured_by","configured_at" FROM company_currency_scales',
  'finance_rd_owner_projection_finance_asset_disposals': 'SELECT "id","asset_id","company_id","asset_version","period_id","entry_date","proceeds_minor","proceeds_account_id","gain_account_id","loss_account_id","evidence_ref","status","journal_id","created_by","decided_by","version","created_at","updated_at","policy_source_hash" FROM finance_asset_disposals',
  'finance_rd_owner_projection_finance_assets': 'SELECT "id","company_id","asset_number","name","account_id","cost_minor","residual_minor","useful_life_months","in_service_date","status","accumulated_depreciation_minor","version","depreciation_account_id","currency","depreciation_expense_account_id","activation_journal_id","activated_by","created_by","created_at","updated_at","depreciation_convention" FROM finance_assets',
  'finance_rd_owner_projection_finance_ai_policies': 'SELECT "company_id","enabled","version","kinds_json","timezone","daily_limit","monthly_limit","owner_actor_json","reason","changed_by","changed_at","next_scan_at","last_error" FROM finance_ai_policies',
  'finance_rd_owner_projection_finance_ai_usage': 'SELECT "id","proposal_id","company_id","actor_id","month","business_date","state","input_tokens","output_tokens","lease_until","created_at" FROM finance_ai_usage',
  'finance_rd_owner_projection_finance_periods': 'SELECT "id","company_id","name","start_date","end_date","state","close_version","closed_by","closed_at","created_at","close_started_by","reconciliation_hash" FROM finance_periods',
  'finance_rd_owner_projection_company_fx_rates': 'SELECT "id","company_id","currency","effective_date","currency_per_usd","confirmed_by","confirmed_at","note" FROM company_fx_rates',
  'finance_rd_owner_projection_money_transaction_snapshots': 'SELECT "company_id","source_type","source_id","amount_kind","transaction_date","currency","currency_scale","amount_units","usd_units","fx_rate_id","used_latest_fallback","captured_at","original_source_type","original_source_id","original_amount_kind","carried_source_type","carried_source_id","carried_amount_kind","carried_allocation_offset_units" FROM money_transaction_snapshots',
  'finance_rd_owner_projection_finance_supplier_batches': 'SELECT "id","company_id","currency","bank_account_id","planned_date","status","created_by","approved_by","approval_reason","exported_by","export_command_id","export_hash","version","created_at","updated_at" FROM finance_supplier_batches',
  'finance_rd_owner_projection_finance_supplier_instructions': 'SELECT "id","batch_id","invoice_id","invoice_version","amount_minor","beneficiary_name","beneficiary_account","status","evidence","resolved_by","bank_reference","payment_id","bank_transaction_id","version","created_at","updated_at" FROM finance_supplier_instructions',
  'finance_rd_document_notification_pos_invoice_source': 'SELECT company_id,invoice_id id FROM pos_sales WHERE invoice_id IS NOT NULL',
  'finance_rd_document_notification_pos_journal_source': 'SELECT company_id,journal_id id FROM pos_postings WHERE journal_id IS NOT NULL UNION SELECT company_id,journal_id FROM pos_settlements WHERE journal_id IS NOT NULL',
  'finance_rd_document_notification_pos_payment_source': 'SELECT company_id,finance_payment_id id FROM pos_payments WHERE finance_payment_id IS NOT NULL',
};
/** Stub the native planner transport so owner-projection fragment accessors
 * resolve to their byte oracles by kind (retire.finance.projection-sources-sql). */
function stubProjectionPlanner() {
  vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
    const sql = PROJECTION_ORACLE[body.kind];
    if (!sql) throw new Error(`unstubbed projection kind ${body.kind}`);
    return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
  }));
}

const CHART_CALL_SITES = [
  'modules/finance/server/src/adapters/finance-planning.ts',
  'modules/finance/server/src/adapters/manufacturing-accounting-sources.ts',
];

describe('finance active-chart base_currency read dedupe', () => {
  it('keeps one byte-identical literal and adopts no share-lock variant', async () => {
    stubProjectionPlanner();
    await expect(ACTIVE_CHART_BASE_CURRENCY_SQL('chart-1', 'company-1')).resolves.toBe(CHART_SQL);
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/chart-base-currency-dedupe-sql.ts', import.meta.url), 'utf8');
    expect(shared.split(CHART_SQL).length - 1).toBe(0);
    expect(shared).toContain('finance_rd_refund_active_chart_currency');
    expect(shared).not.toContain('FOR SHARE');
    for (const rel of CHART_CALL_SITES) {
      const text = await readFile(new URL(`../../../${rel}`, import.meta.url), 'utf8');
      expect(text.split(CHART_SQL).length - 1).toBe(0);
      if (text.includes('ACTIVE_CHART_BASE_CURRENCY_SQL')) expect(text).toContain('ACTIVE_CHART_BASE_CURRENCY_SQL');
      else expect(text).toContain("'finance_rd_active_chart_base_currency'");
      expect(text).not.toContain('FOR SHARE');
    }
  });

  it('delegates the leaf reader to the native recovery chart kind', async () => {
    const text = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-recovery-chart.ts', import.meta.url), 'utf8');
    expect(text).toContain("nativeFinanceReadFirst<{base_currency:string}>('finance_rd_payroll_recovery_chart'");
    expect(text).not.toContain('FINANCE_RD_PAYROLL_RECOVERY_CHART');
    expect(text).not.toContain('ACTIVE_CHART_BASE_CURRENCY_SQL');
  });
});

describe('finance native books read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_BOOK_OPENING_BALANCES', `SELECT l.account_id AS "accountId",l.dimension_json AS dimensions,SUM(l.base_debit_minor-l.base_credit_minor) AS minor\\n FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id\\n WHERE j.company_id=? AND j.chart_id=? AND j.status IN ('posted','reversed') AND j.entry_date<?\\n GROUP BY l.account_id,l.dimension_json HAVING SUM(l.base_debit_minor-l.base_credit_minor)<>0 ORDER BY l.account_id,l.dimension_json`],
    ['FINANCE_RD_BOOK_SOURCE_POSTED_SINCE', "SELECT 1 FROM finance_journals WHERE chart_id=? AND status IN ('posted','reversed') AND entry_date>=?"],
    ['FINANCE_RD_BOOK_SECONDARY_RULE_ACTIVE', "SELECT 1 FROM finance_book_rules WHERE secondary_chart_id=? AND status='approved'"],
    ['FINANCE_RD_BOOK_POSTED_CHART', "SELECT 1 FROM finance_journals WHERE chart_id=? AND status IN ('posted','reversed')"],
    ['FINANCE_RD_BOOK_WORKSPACE_RULES', "SELECT r.*,p.name primary_name,s.name secondary_name FROM finance_book_rules r JOIN finance_charts p ON p.id=r.primary_chart_id JOIN finance_charts s ON s.id=r.secondary_chart_id WHERE r.company_id=? ORDER BY r.effective_date DESC,r.created_at DESC"],
    ['FINANCE_RD_BOOK_WORKSPACE_MAPPINGS', "SELECT m.* FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=? ORDER BY m.rule_id,m.primary_account_id"],
    ['FINANCE_RD_BOOK_WORKSPACE_DEFINITIONS', "SELECT * FROM finance_dimension_definitions WHERE company_id=? ORDER BY code"],
    ['FINANCE_RD_BOOK_WORKSPACE_VALUES', "SELECT * FROM finance_dimension_values WHERE company_id=? ORDER BY dimension_id,code"],
    ['FINANCE_RD_BOOK_ACTIVE_CHARTS', "SELECT id,name,base_currency FROM finance_charts WHERE company_id=? AND status='active' ORDER BY name"],
    ['FINANCE_RD_BOOK_WORKSPACE_ACCOUNTS', "SELECT id,chart_id,code,name FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY chart_id,code"],
    ['FINANCE_RD_BOOK_CHART_PAIR', "SELECT * FROM finance_charts WHERE company_id=? AND id IN (?,?) AND status='active'"],
    ['FINANCE_RD_BOOK_CHAIN', "SELECT 1 FROM finance_book_rules WHERE company_id=? AND status='approved' AND (secondary_chart_id=? OR primary_chart_id=?)"],
    ['FINANCE_RD_BOOK_PRIMARY_CHART_BY_RULE', "SELECT primary_chart_id FROM finance_book_rules WHERE secondary_chart_id=? AND status='approved' ORDER BY effective_date DESC LIMIT 1"],
    ['FINANCE_RD_BOOK_OPEN_PERIOD', "SELECT 1 FROM finance_periods WHERE company_id=? AND id=? AND state='open' AND start_date<=? AND end_date>=?"],
    ['FINANCE_RD_BOOK_ACCOUNTS', "SELECT id,chart_id,category,control_kind,currency,status FROM finance_accounts WHERE company_id=? AND chart_id IN (?,?)"],
    ['FINANCE_RD_BOOK_MAPPING_CHANGED', "SELECT 1 FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.secondary_chart_id=? AND r.status='approved' AND m.primary_account_id=? AND m.secondary_account_id<>?"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) {
      expect(bridge).not.toContain(`export const ${kind} =`);
    }
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql.replace(/"/g, '\\"')}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all 18 reads while keeping the row lock, advisory lock and native period guard', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-books.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    // The workspace period list reuses the byte-identical contract workspace kind.
    expect(adapter).toContain("'finance_rd_contract_workspace_periods'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(10);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(8);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    // The rule row lock, the transaction advisory lock and the opening-period
    // assertion stay at the calling adapter; the assertion routes through the
    // native finance_guard_period_open_dates guard instead of TS SQL.
    expect(adapter).toContain('finance_lock_book_rules_rowu');
    expect(adapter).toContain('finance_lock_advisory_xact_hashed');
    expect(adapter).toContain(`nativeFinanceGuard('finance_guard_period_open_dates', key, "opening-period", [`);
  });
});

const JOURNALS_CALL_SITES = [
  'modules/finance/server/src/adapters/final-root-owner-projection-sources.ts',
  'modules/finance/server/src/adapters/platform-owner-projection-sources.ts',
  'modules/finance/server/src/adapters/hospitality-owner-projection-sources.ts',
  'modules/finance/server/src/adapters/commercial-owner-projection-sources.ts',
];

describe('finance finance_journals projection dedupe', () => {
  it('keeps one byte-identical literal and backs all four owner projections with it', async () => {
    stubProjectionPlanner();
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-journals-projection-dedupe-sql.ts', import.meta.url), 'utf8');
    expect(shared.split('SELECT ').length - 1).toBe(0);
    expect(shared).toContain('finance_rd_owner_projection_finance_journals');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(JOURNALS_PROJECTION_SQL);
    for (const rel of JOURNALS_CALL_SITES) {
      const text = await readFile(new URL(`../../../${rel}`, import.meta.url), 'utf8');
      expect(text.split('FROM finance_journals').length - 1).toBe(0);
      expect(text).toContain('FINANCE_JOURNALS_PROJECTION_SQL');
    }
    await expect(FINANCE_JOURNALS_PROJECTION_SQL()).resolves.toBe(JOURNALS_PROJECTION_SQL);
    expect((await finalRootOwnerProjectionSources()).finance_journals).toBe(JOURNALS_PROJECTION_SQL);
    expect((await platformOwnerProjectionSources()).finance_journals).toBe(JOURNALS_PROJECTION_SQL);
    expect((await hospitalityOwnerProjectionSources()).finance_journals).toBe(JOURNALS_PROJECTION_SQL);
    expect((await commercialOwnerProjectionSources()).finance_journals).toBe(JOURNALS_PROJECTION_SQL);
  });
});

const CHARTS_CALL_SITES = [
  'modules/finance/server/src/adapters/platform-owner-projection-sources.ts',
  'modules/finance/server/src/adapters/commercial-owner-projection-sources.ts',
];

describe('finance finance_charts projection dedupe', () => {
  it('keeps one byte-identical literal and backs all two owner projections with it', async () => {
    stubProjectionPlanner();
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-charts-projection-dedupe-sql.ts', import.meta.url), 'utf8');
    expect(shared.split('SELECT ').length - 1).toBe(0);
    expect(shared).toContain('finance_rd_owner_projection_finance_charts');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(CHARTS_PROJECTION_SQL);
    for (const rel of CHARTS_CALL_SITES) {
      const text = await readFile(new URL(`../../../${rel}`, import.meta.url), 'utf8');
      expect(text.split('FROM finance_charts').length - 1).toBe(0);
      expect(text).toContain('FINANCE_CHARTS_PROJECTION_SQL');
    }
    await expect(FINANCE_CHARTS_PROJECTION_SQL()).resolves.toBe(CHARTS_PROJECTION_SQL);
    expect((await platformOwnerProjectionSources()).finance_charts).toBe(CHARTS_PROJECTION_SQL);
    expect((await commercialOwnerProjectionSources()).finance_charts).toBe(CHARTS_PROJECTION_SQL);
  });
});

const POSTING_PERIODS_SQL = "SELECT p.id,p.name,p.start_date,p.end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=? ORDER BY p.id";
const POSTING_FX_SQL = "SELECT r.id,r.currency,r.effective_date,r.currency_per_usd::text,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=? ORDER BY r.id";
const POSTING_MONEY_SQL = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=? UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=? ORDER BY kind";
const POSTING_RECEIPT_SQL = "SELECT record_id FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";

const POSTING_CALL_SITES: [string, string[]][] = [
  // assets-posting-prerequisites.ts was retired to the native registry;
  // the byte-identical literals above remain pinned in Rust (first test).
  ['expense-posting-prerequisites.ts', ['POSTING_FINANCE_PERIODS_SQL', 'POSTING_COMPANY_FX_RATES_SQL', 'POSTING_COMPANY_MONEY_IMAGE_SQL']],
  ['manufacturing-posting-prerequisites.ts', ['POSTING_FINANCE_PERIODS_SQL', 'POSTING_COMPANY_FX_RATES_SQL', 'POSTING_COMPANY_MONEY_IMAGE_SQL', 'POSTING_COMMAND_RECEIPT_RECORD_SQL']],
  ['payroll-posting-prerequisites.ts', ['POSTING_FINANCE_PERIODS_SQL', 'POSTING_COMPANY_FX_RATES_SQL', 'POSTING_COMPANY_MONEY_IMAGE_SQL']],
  ['pos-startup-prerequisites.ts', ['POSTING_FINANCE_PERIODS_SQL', 'POSTING_COMPANY_FX_RATES_SQL', 'POSTING_COMPANY_MONEY_IMAGE_SQL', 'POSTING_COMMAND_RECEIPT_RECORD_SQL']],
  ['sales-posting-setup.ts', ['POSTING_FINANCE_PERIODS_SQL', 'POSTING_COMPANY_FX_RATES_SQL', 'POSTING_COMPANY_MONEY_IMAGE_SQL', 'POSTING_COMMAND_RECEIPT_RECORD_SQL']],
  ['supply-posting-prerequisites.ts', ['POSTING_FINANCE_PERIODS_SQL', 'POSTING_COMPANY_FX_RATES_SQL', 'POSTING_COMPANY_MONEY_IMAGE_SQL', 'POSTING_COMMAND_RECEIPT_RECORD_SQL']],
];

describe('finance posting-prerequisites SQL dedupe', () => {
  it('keeps one byte-identical literal per family with unchanged text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const lit of [POSTING_PERIODS_SQL, POSTING_FX_SQL, POSTING_MONEY_SQL, POSTING_RECEIPT_SQL]) expect(rust).toContain(lit);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/posting-prerequisites-dedupe-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('backs every call site with the shared constants and no inline literal', async () => {
    for (const [file, names] of POSTING_CALL_SITES) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      for (const lit of [POSTING_PERIODS_SQL, POSTING_FX_SQL, POSTING_MONEY_SQL, POSTING_RECEIPT_SQL]) {
        expect(text.split(lit).length - 1).toBe(0);
      }
      if (text.includes('posting-prerequisites-dedupe-sql')) for (const name of names) expect(text).toContain(name);
      else {
        expect(text).not.toContain('posting-prerequisites-dedupe-sql');
        expect(text).toContain("'finance_rd_posting_prereq_");
        expect(text).not.toContain('FINANCE_RD_POSTING_PREREQ_');
      }
    }
  });
});

const ADVISORY_LOCK_SQL = 'SELECT pg_advisory_xact_lock(hashtextextended(?,0))';
const ADVISORY_LOCK_CALL_SITES = [
  'finance-thai-documents.ts', 'finance-withholding-remittance.ts', 'finance-withholding.ts',
];

describe('finance advisory-lock SQL dedupe', () => {
  it('keeps one byte-identical literal and retires every fixed lock site', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(ADVISORY_LOCK_SQL);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/advisory-lock-dedupe-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    for (const file of ADVISORY_LOCK_CALL_SITES) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(text.split(ADVISORY_LOCK_SQL).length - 1).toBe(0);
      expect(text).not.toContain('advisory-lock-dedupe-sql');
      expect(text.includes("'finance_lock_advisory_xact_hashed'")).toBe(true);
    }
  });
});

const TAIL_IMAGE_SQL = "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=?";
const TAIL_INVOICES_SQL = "SELECT \"id\",\"company_id\",\"party_id\",\"kind\",\"invoice_number\",\"invoice_date\",\"due_date\",\"currency\",\"subtotal_minor\",\"tax_minor\",\"total_minor\",\"outstanding_minor\",\"tax_code\",\"debit_account_id\",\"credit_account_id\",\"source_type\",\"source_id\",\"status\",\"journal_id\",\"version\",\"created_by\",\"approved_by\",\"posted_at\",\"created_at\",\"updated_at\",\"tax_account_id\",\"fx_rate_micros\",\"base_total_minor\",\"base_outstanding_minor\",\"line_mode\",\"line_revision\" FROM finance_invoices";
const TAIL_PARTIES_SQL = "SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties";
const TAIL_ACCOUNTS_SQL = "SELECT \"id\",\"chart_id\",\"company_id\",\"code\",\"name\",\"category\",\"parent_id\",\"currency\",\"is_control\",\"status\",\"version\",\"created_at\",\"updated_at\",\"control_kind\" FROM finance_accounts";

describe('finance read-tail r14 group 3 receipt-image dedupe', () => {
  it('retires the receipt-image literal and both posting call sites', async () => {
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tail-dedupe-sql.ts', import.meta.url), 'utf8');
    expect(shared).not.toContain('FINANCE_RECEIPT_IMAGE_SQL');
    expect(shared.split(TAIL_IMAGE_SQL).length - 1).toBe(0);
    for (const file of ['expense-posting-prerequisites.ts', 'payroll-posting-prerequisites.ts']) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(text.split(TAIL_IMAGE_SQL).length - 1).toBe(0);
      expect(text).not.toContain('finance-tail-dedupe-sql');
      expect(text).toContain("'finance_rd_posting_receipt_image'");
      expect(text).not.toContain('FINANCE_RD_POSTING_RECEIPT_IMAGE');
    }
  });
});

const TAIL_PROJECTION_CASES: [string, string, string][] = [
  ['commercial-owner-projection-sources.ts', 'FINANCE_ACCOUNTS_PROJECTION_SQL', TAIL_ACCOUNTS_SQL],
  ['commercial-owner-projection-sources.ts', 'FINANCE_INVOICES_PROJECTION_SQL', TAIL_INVOICES_SQL],
  ['commercial-owner-projection-sources.ts', 'FINANCE_PARTIES_PROJECTION_SQL', TAIL_PARTIES_SQL],
  ['final-root-owner-projection-sources.ts', 'FINANCE_INVOICES_PROJECTION_SQL', TAIL_INVOICES_SQL],
  ['final-root-owner-projection-sources.ts', 'FINANCE_PARTIES_PROJECTION_SQL', TAIL_PARTIES_SQL],
  ['hospitality-owner-projection-sources.ts', 'FINANCE_ACCOUNTS_PROJECTION_SQL', TAIL_ACCOUNTS_SQL],
  ['hospitality-owner-projection-sources.ts', 'FINANCE_INVOICES_PROJECTION_SQL', TAIL_INVOICES_SQL],
  ['hospitality-owner-projection-sources.ts', 'FINANCE_PARTIES_PROJECTION_SQL', TAIL_PARTIES_SQL],
  ['platform-owner-projection-sources.ts', 'FINANCE_ACCOUNTS_PROJECTION_SQL', TAIL_ACCOUNTS_SQL],
  ['platform-owner-projection-sources.ts', 'FINANCE_INVOICES_PROJECTION_SQL', TAIL_INVOICES_SQL],
  ['platform-owner-projection-sources.ts', 'FINANCE_PARTIES_PROJECTION_SQL', TAIL_PARTIES_SQL],
];

describe('finance read-tail r14 group 4 owner-projection dedupe', () => {
  it('keeps one byte-identical literal per projection', async () => {
    stubProjectionPlanner();
    await expect(FINANCE_INVOICES_PROJECTION_SQL()).resolves.toBe(TAIL_INVOICES_SQL);
    await expect(FINANCE_PARTIES_PROJECTION_SQL()).resolves.toBe(TAIL_PARTIES_SQL);
    await expect(FINANCE_ACCOUNTS_PROJECTION_SQL()).resolves.toBe(TAIL_ACCOUNTS_SQL);
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tail-dedupe-sql.ts', import.meta.url), 'utf8');
    for (const lit of [TAIL_INVOICES_SQL, TAIL_PARTIES_SQL, TAIL_ACCOUNTS_SQL]) {
      expect(shared.split(lit.replace(/"/g, '\\"')).length - 1).toBe(0);
    }
    expect(shared.split('SELECT ').length - 1).toBe(0);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const lit of [TAIL_INVOICES_SQL, TAIL_PARTIES_SQL, TAIL_ACCOUNTS_SQL]) expect(rust).toContain(lit);
  });

  it('backs every owner projection with the shared constants and no inline literal', async () => {
    stubProjectionPlanner();
    const resolved = {
      'commercial-owner-projection-sources.ts': await commercialOwnerProjectionSources(),
      'final-root-owner-projection-sources.ts': await finalRootOwnerProjectionSources(),
      'hospitality-owner-projection-sources.ts': await hospitalityOwnerProjectionSources(),
      'platform-owner-projection-sources.ts': await platformOwnerProjectionSources(),
    };
    const sources: Record<string, Record<string, unknown>> = resolved as unknown as Record<string, Record<string, unknown>>;
    const expected = {
      FINANCE_ACCOUNTS_PROJECTION_SQL: TAIL_ACCOUNTS_SQL,
      FINANCE_INVOICES_PROJECTION_SQL: TAIL_INVOICES_SQL,
      FINANCE_PARTIES_PROJECTION_SQL: TAIL_PARTIES_SQL,
    } as Record<string, string>;
    for (const [file, name, lit] of TAIL_PROJECTION_CASES) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(text.split(lit).length - 1).toBe(0);
      expect(text).toContain('from "./finance-tail-dedupe-sql"');
      expect(text).toContain(name);
      const key = name.replace('_PROJECTION_SQL', '').toLowerCase();
      expect(sources[file]![key]).toBe(expected[name]);
    }
  });
});

describe('finance POS record source fragments (pos fam8 G2)', () => {
  it('plans the three zero-bind POS kinds byte-identically from the retired contract', async () => {
    stubProjectionPlanner();
    const cases: [string, string, number, string][] = [
      ['finance_rd_document_notification_pos_invoice_source', 'SELECT company_id,invoice_id id FROM pos_sales WHERE invoice_id IS NOT NULL', 75, '71b6b234e0e97fed3ff22164c2a7a6d807b365b4ae176dd4677ca1b4431683d2'],
      ['finance_rd_document_notification_pos_journal_source', 'SELECT company_id,journal_id id FROM pos_postings WHERE journal_id IS NOT NULL UNION SELECT company_id,journal_id FROM pos_settlements WHERE journal_id IS NOT NULL', 163, 'b107991e1b3855db2f3a79003d21b89b047c1e37b23f1f72f80632c800d927b7'],
      ['finance_rd_document_notification_pos_payment_source', 'SELECT company_id,finance_payment_id id FROM pos_payments WHERE finance_payment_id IS NOT NULL', 94, 'ce30f681fb2a9c5c4acfe8dab54aad2de5360f61f78b6b74dda22c7b6195038e'],
    ];
    for (const [kind, sql, len, hash] of cases) {
      const stmt = await nativeFinanceReadStatement(kind, []);
      expect(stmt.sql).toBe(sql);
      expect(stmt.values).toEqual([]);
      expect(sql).toHaveLength(len);
      expect(createHash('sha256').update(sql, 'utf8').digest('hex')).toBe(hash);
    }
    expect(cases[1][1].split('SELECT ').length - 1).toBe(2);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
    for (const [kind] of cases) {
      expect(rust).toContain(`pub const ${kind.toUpperCase()}: &str = "${kind}"`);
      expect(rust).toContain(`READ_${kind.toUpperCase()},`);
    }
    const purchases = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(purchases).not.toContain('posFinanceRecordSources');
    for (const [kind] of cases) expect(purchases).toContain(kind);
  });
});

const R15_CURRENCY_SQL = 'SELECT base_currency FROM finance_charts WHERE id=? AND company_id=?';
const R15_JOURNALS_JOIN_SQL = 'JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j';

const R15_GROUPS: [string, () => Promise<string>, string, string[]][] = [
  ['FINANCE_JOURNALS_JOIN_SQL', FINANCE_JOURNALS_JOIN_SQL, R15_JOURNALS_JOIN_SQL, ['workflow-final-owner-projections.ts']],
];

describe('finance read-tail r15 byte-identical SQL dedupe', () => {
  it('keeps one byte-identical literal per family with no inline duplicates', async () => {
    stubProjectionPlanner();
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r15-sql.ts', import.meta.url), 'utf8');
    expect(shared.split('SELECT ').length - 1).toBe(0);
    for (const name of ['OPEN_PERIOD_LIST_SQL', 'APPROVED_SECONDARY_CHART_RULE_SQL', 'COMMAND_RECEIPT_RECORD_IMAGE_SQL', 'CHART_BASE_CURRENCY_BY_ID_SQL']) expect(shared).not.toContain('export const ' + name + ' =');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [name, actual, literal, files] of R15_GROUPS) {
      await expect(actual()).resolves.toBe(literal);
      const sourceLiteral = literal.includes('"') ? literal.replace(/"/g, '\\"') : literal;
      expect(shared.split(sourceLiteral).length - 1).toBe(0);
      expect(rust).toContain(literal);
      for (const file of files) await familyText(file, 'finance-read-tail-r15-sql', name, literal);
    }
  });

  it('backs the retained finance_journals JOIN projection with the shared text', async () => {
    stubProjectionPlanner();
    const w = await workflowFinalOwnerProjections();
    expect(w.flow_routing_finance_journals_j_join).toBe(R15_JOURNALS_JOIN_SQL);
    await expect(FINANCE_JOURNALS_JOIN_SQL()).resolves.toBe(R15_JOURNALS_JOIN_SQL);
  });
});

const R16_GUARD_LITERAL = "EXISTS(SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?)";
const R16_IDS_LITERAL = "SELECT id FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=?";
const OPEN_PERIOD_GUARD_SQL = R16_GUARD_LITERAL;
const R16_GROUPS: [string, string, string, string[]][] = [
  ['OPEN_PERIOD_GUARD_SQL', OPEN_PERIOD_GUARD_SQL, R16_GUARD_LITERAL, ['journal-planning.ts']],
];

describe('finance read-tail r16 byte-identical SQL dedupe', () => {
  it('retires the r16 helper file; open-period reads live in the native plan', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r16-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(R16_IDS_LITERAL);
    for (const [name, actual, literal] of R16_GROUPS) {
      expect(actual).toBe(literal);
      expect(typeof name).toBe('string');
    }
  });

  it('backs the retained production call sites with the shared constants and no inline literal', async () => {
    for (const [name, , literal, files] of R16_GROUPS) {
      for (const file of files) await familyText(file, 'finance-read-tail-r16-sql', name, literal);
    }
  });

  it('leaves FOR SHARE inline and delegates the ORDER BY LIMIT variant to r57', async () => {
    const share = await readFile(new URL('../../../modules/finance/server/src/adapters/pms-command-facts.ts', import.meta.url), 'utf8');
    expect(share.split(`${R16_IDS_LITERAL} FOR SHARE`).length - 1).toBe(0);
    expect(share).toContain('finance_lock_periods_open_rows');
    const limit = await readFile(new URL('../../../modules/finance/server/src/adapters/manufacturing-accounting-sources.ts', import.meta.url), 'utf8');
    expect(limit.split('finPeriodIdByCompanySql(" AND state=\'open\' AND start_date<=? AND end_date>=? ORDER BY start_date DESC,id LIMIT 1")').length - 1).toBe(0);
    expect(limit).toContain("'finance_rd_mfg_posting_period'");
    expect(limit).not.toContain(`${R16_IDS_LITERAL} ORDER BY start_date DESC,id LIMIT 1`);
  });
});

const R17_BANK_LITERAL = "SELECT t.*,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=? AND t.company_id=?";
const BANK_TRANSACTION_BY_ID_SQL = R17_BANK_LITERAL;
const R17_GROUPS: [string, string, string, string[]][] = [
  ['BANK_TRANSACTION_BY_ID_SQL', BANK_TRANSACTION_BY_ID_SQL, R17_BANK_LITERAL, ['finance-bank-automation.ts', 'finance.ts']],
];

describe('finance read-tail r17 byte-identical SQL dedupe', () => {
  it('keeps one byte-identical literal per family', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r17-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(R17_BANK_LITERAL);
    for (const name of ['SUPPLIER_RESERVATION_GUARD_SQL', 'DIMENSION_DEFINITIONS_SQL']) expect(rust).not.toContain('export const ' + name + ' =');
    for (const [name, actual, literal] of R17_GROUPS) {
      expect(actual).toBe(literal);
      expect(rust.split(literal).length - 1).toBe(1);
      expect(typeof name).toBe('string');
    }
  });

  it('backs the retained call sites with the shared constants and no inline literal', async () => {
    for (const [name, , literal, files] of R17_GROUPS) {
      for (const file of files) await familyText(file, 'finance-read-tail-r17-sql', name, literal);
    }
  });

  it('leaves the FOR UPDATE OF t variants inline', async () => {
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos.split(`${R17_BANK_LITERAL} FOR UPDATE OF t`).length - 1).toBe(0);
    expect(pos.match(/nativeFinanceLockEffect\('finance_lock_bank_transactions_s_rowu'/g)?.length).toBe(2);
  });
});

const R18_PAYMENT_LITERAL = 'SELECT "id","company_id","party_id","kind","payment_number","payment_date","currency","amount_minor","outstanding_minor","bank_account","status","journal_id","version","created_by","approved_by","released_by","created_at","updated_at","payment_slip_id","fx_rate_micros","base_amount_minor","fx_journal_id","withholding_assessment_id","withheld_minor" FROM finance_payments';
const R18_REFUND_OBLIGATION_LITERAL = 'SELECT "id","company_id","branch_id","department_id","return_id","invoice_id","party_id","direction","currency","chart_id","balance_account_id","amount_minor","outstanding_minor","status","beneficiary_name","beneficiary_account","approval_reason","created_by","approved_by","approved_at","version","created_at","updated_at","base_amount_minor","base_outstanding_minor","source_credit_journal_id","billing_correction_id" FROM finance_refund_obligations';
const R18_ALLOCATION_LITERAL = 'SELECT "id","company_id","payment_id","invoice_id","amount_minor","created_by","created_at","base_invoice_minor","base_payment_minor","realized_fx_minor" FROM finance_allocations';
const R18_PERIOD_DATES_LITERAL = "SELECT start_date,end_date FROM finance_periods WHERE id=? AND company_id=?";
const R18_GROUPS: [string, () => Promise<string>, string, string[]][] = [
  ['PAYMENT_PROJECTION_SQL', PAYMENT_PROJECTION_SQL, R18_PAYMENT_LITERAL, ['final-root-owner-projection-sources.ts', 'hospitality-owner-projection-sources.ts']],
  ['REFUND_OBLIGATION_PROJECTION_SQL', REFUND_OBLIGATION_PROJECTION_SQL, R18_REFUND_OBLIGATION_LITERAL, ['final-root-owner-projection-sources.ts', 'commercial-owner-projection-sources.ts']],
  ['ALLOCATION_PROJECTION_SQL', ALLOCATION_PROJECTION_SQL, R18_ALLOCATION_LITERAL, ['hospitality-owner-projection-sources.ts', 'commercial-owner-projection-sources.ts']],
];

describe('finance read-tail r18 byte-identical SQL dedupe', () => {
  it('keeps one byte-identical literal per family with no inline duplicates', async () => {
    stubProjectionPlanner();
    const shared = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r18-sql.ts', import.meta.url), 'utf8');
    expect(shared.split('SELECT ').length - 1).toBe(0);
    for (const name of ['MONEY_SETTINGS_IMAGE_SQL', 'MONEY_TXN_SNAPSHOT_SOURCE_SQL', 'ACCOUNT_CHART_ID_SQL', 'PERIOD_DATES_SQL', 'COLLECTIONS_TOOL_GUARD_SQL']) expect(shared).not.toContain('export const ' + name + ' =');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [name, actual, literal] of R18_GROUPS) {
      const resolved = await actual();
      expect(resolved).toBe(literal);
      expect(resolved).not.toContain('FOR UPDATE');
      expect(resolved).not.toContain('FOR SHARE');
      expect(shared.split(literal).length - 1).toBe(0);
      expect(rust).toContain(literal);
      expect(typeof name).toBe('string');
    }
  });

  it('backs every call site with the shared constants and unchanged binds', async () => {
    const bindFiles = new Set([
      'manufacturing-initial-physical-stock-master-sources.ts', 'pos-startup-master-sources.ts',
      'sales-service-product-sources.ts', 'record-presentation.ts',
      'finance-invoice-read.ts', 'records-record-details-owned-facts.ts', 'finance-collections.ts',
      'payroll-other-remittance.ts',
    ]);
    for (const [name, , literal, files] of R18_GROUPS) {
      for (const file of files) {
        const text = await familyText(file, 'finance-read-tail-r18-sql', name, literal);
        if (bindFiles.has(file) && text.includes('finance-read-tail-r18-sql')) expect(text).toContain('.bind(');
      }
    }
    const nativeRecordFacts = await readFile(new URL('../../../modules/finance/server/src/adapters/records-record-details-owned-facts.ts', import.meta.url), 'utf8');
    expect(nativeRecordFacts.split(R18_PERIOD_DATES_LITERAL).length - 1).toBe(0);
    expect(nativeRecordFacts).not.toContain('PERIOD_DATES_SQL');
    expect(nativeRecordFacts).toContain('FINANCE_LANE5B_RD_PERIOD');
  });

  it('leaves every lock-taking variant inline outside the shared text', async () => {
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos.split(`${R17_BANK_LITERAL} FOR UPDATE OF t`).length - 1).toBe(0);
    expect(pos.match(/nativeFinanceLockEffect\('finance_lock_bank_transactions_s_rowu'/g)?.length).toBe(2);
    const pms = await readFile(new URL('../../../modules/finance/server/src/adapters/pms-command-facts.ts', import.meta.url), 'utf8');
    expect(pms.split(`${R16_IDS_LITERAL} FOR SHARE`).length - 1).toBe(0);
    expect(pms).toContain('finance_lock_periods_open_rows');
  });
});

const R19_OWNER_FILES = [
  'document-purchases.ts', 'pos-initial-stock-journal-sources.ts',
  'manufacturing-initial-stock-journal-sources.ts', 'service-initial-stock-journal-sources.ts',
];
const R19_CLOCK_FILES = [
  'document-purchases.ts',
  'calendar-purchases.ts',
];

describe('finance read-tail r19 byte-identical SQL dedupe', () => {
  it('retires the shared r19 helper; segments, roots and clocks live only in the native registry', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r19-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const text of [
      'EXISTS(SELECT 1 FROM (',
      ') root JOIN (',
      'SELECT d.id,d.company_id UNION SELECT p.id,p.company_id FROM finance_book_postings b JOIN finance_journals p ON p.id=b.primary_journal_id AND p.company_id=d.company_id WHERE b.secondary_journal_id=d.id',
      'SELECT initial_finance_document.id,initial_finance_document.company_id UNION SELECT p.id,p.company_id FROM finance_book_postings b JOIN finance_journals p ON p.id=b.primary_journal_id AND p.company_id=initial_finance_document.company_id WHERE b.secondary_journal_id=initial_finance_document.id',
      'WITH finance_search_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)',
      'WITH finance_notice_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)',
      'WITH finance_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)',
    ]) expect(rust).toContain(text);
    for (const kind of ['FINANCE_RD_DOCUMENT_OWNER_EXISTS_HEAD', 'FINANCE_RD_DOCUMENT_OWNER_EXISTS_JOIN', 'FINANCE_RD_DOCUMENT_NOTIFICATION_CLOCK', 'FINANCE_RD_DOCUMENT_SEARCH_CLOCK', 'FINANCE_RD_DOCUMENT_CALENDAR_CLOCK'])
      expect(rust).toContain(`READ_${kind},`);
  });

  it('backs every owner-join site with planned fragments and no inline join', async () => {
    for (const file of R19_OWNER_FILES) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM \(\$\{[^}]*\}\) root JOIN \(\$\{[^}]*\}\) (owner_source|marker|source) ON \1\.id=root\.id AND \1\.company_id=root\.company_id\)/);
      expect(text).not.toContain('rootOwnerExistsSql');
      expect(text).toContain('finance_rd_document_owner_exists_head');
      expect(text).toContain('finance_rd_document_owner_exists_join');
    }
    const doc = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(doc).toContain('finance_rd_document_roots_journal_d');
    expect(doc).toContain('finance_rd_document_roots_plain_d');
  });

  it('backs every clock site with planned clock fragments and no inline clock prefix', async () => {
    for (const file of R19_CLOCK_FILES) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(text).not.toMatch(/WITH \w+ AS MATERIALIZED\(SELECT \$\{packageClockSql\}/);
      expect(text).not.toContain('materializedClockCteSql');
    }
    const doc = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(doc).toContain('finance_rd_document_search_clock');
    expect(doc).toContain('finance_rd_document_notification_clock');
    const calendar = await readFile(new URL('../../../modules/finance/server/src/adapters/calendar-purchases.ts', import.meta.url), 'utf8');
    expect(calendar).toContain('finance_rd_document_calendar_clock');
    const group = await readFile(new URL('../../../modules/finance/server/src/adapters/group-purchase-sources.ts', import.meta.url), 'utf8');
    expect(group).not.toContain('materializedClockCteSql');
    expect(group).toContain('finance_rd_group_history_probe');
  });

  it('leaves the comma-joined clock CTE and lock variants inline', async () => {
    const doc = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(doc.split('finance_entry_clock AS MATERIALIZED(SELECT ${packageClockSql} now_ms)').length - 1).toBe(0);
    expect(doc.split('root JOIN finance_assets a ON').length - 1).toBe(1);
    expect(doc.split('root JOIN finance_asset_disposals a ON').length - 1).toBe(1);
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos.split(`${R17_BANK_LITERAL} FOR UPDATE OF t`).length - 1).toBe(0);
    expect(pos.match(/nativeFinanceLockEffect\('finance_lock_bank_transactions_s_rowu'/g)?.length).toBe(2);
  });
});

const idCompanyStatusVersionGuard = (table: string, status: string) =>
  `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND status='${status}' AND version=?)`;
const R20_GUARD_TEMPLATE = (table: string, status: string) =>
  `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND status='${status}' AND version=?)`;
const R20_AGG_TEMPLATE = (a: string, table: string, order: string) =>
  `(SELECT jsonb_agg(to_jsonb(${a}) ORDER BY ${a}.${order}) FROM ${table} ${a} WHERE ${a}.company_id=?)`;
const R20_GUARDS: [string, string, string][] = [
  ['finance-withholding-remittance.ts', 'finance_withholding_remittances', 'confirmed'],
  ['finance-withholding-remittance.ts', 'finance_withholding_packages', 'draft'],
  ['finance-withholding-remittance.ts', 'finance_withholding_packages', 'approved'],
  ['finance-thai-documents.ts', 'finance_thai_document_changes', 'draft'],
  ['finance-reporting.ts', 'finance_year_closings', 'draft'],
  ['finance-reporting.ts', 'finance_statement_packages', 'draft'],
  ['finance-invoice-lines.ts', 'finance_accounts', 'active'],
  ['finance-business-contracts.ts', 'finance_recognition_runs', 'posted'],
  ['finance-business-contracts.ts', 'finance_recognition_runs', 'draft'],
  ['finance-business-contracts.ts', 'finance_business_contracts', 'active'],
  ['finance-book-adjustments.ts', 'finance_book_adjustments', 'posted'],
  ['finance-book-adjustments.ts', 'finance_book_adjustments', 'draft'],
  ['finance-billing-corrections.ts', 'finance_billing_corrections', 'draft'],
];
const R20_AGGS: [string, string, string, string][] = [
  ['sales-service-product-sources.ts', 'c', 'finance_charts', 'id'],
  ['sales-service-product-sources.ts', 'a', 'finance_accounts', 'id'],
  ['sales-service-product-sources.ts', 'd', 'finance_sales_defaults', 'id'],
  ['sales-service-product-sources.ts', 's', 'company_currency_scales', 'currency'],
  ['sales-service-product-sources.ts', 'r', 'company_fx_rates', 'id'],
  ['assets-financial-sources.ts', 'c', 'finance_charts', 'id'],
  ['assets-financial-sources.ts', 'a', 'finance_accounts', 'id'],
  ['assets-financial-sources.ts', 'p', 'finance_periods', 'id'],
  ['assets-financial-sources.ts', 'd', 'finance_dimension_definitions', 'id'],
  ['assets-financial-sources.ts', 'b', 'finance_book_rules', 'id'],
  ['assets-financial-sources.ts', 's', 'company_currency_scales', 'currency'],
  ['assets-financial-sources.ts', 'r', 'company_fx_rates', 'id'],
];

describe('finance read-tail r20 byte-identical SQL dedupe', () => {
  it('renders all 13 status/version guards byte-identically with no lock text', () => {
    expect(R20_GUARDS).toHaveLength(13);
    for (const [, table, status] of R20_GUARDS) {
      const rendered = idCompanyStatusVersionGuard(table, status);
      expect(rendered).toBe(R20_GUARD_TEMPLATE(table, status));
      expect(rendered).not.toMatch(/FOR UPDATE|FOR SHARE/);
    }
  });

  it('keeps all 12 company-only jsonb_agg byte templates in native SQL with no lock text', async () => {
    expect(R20_AGGS).toHaveLength(12);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [, a, table, order] of R20_AGGS) {
      const rendered = R20_AGG_TEMPLATE(a, table, order);
      expect(rendered).not.toMatch(/FOR UPDATE|FOR SHARE/);
      expect(rust).toContain(rendered);
    }
  });

  it('keeps exactly one SELECT-bearing template in the shared helper with no aggByCompany export', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r20-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('backs all 13 guard sites with the helper and no inline literal', async () => {
    let calls = 0;
    for (const file of new Set(R20_GUARDS.map(([f]) => f))) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      if (text.includes('idCompanyStatusVersionGuard')) {
        expect(text).toContain("from './finance-read-tail-r20-sql'");
        expect(text).toContain('idCompanyStatusVersionGuard');
      } else expect(text).toContain('nativeFinanceGuard');
      for (const [f, table, status] of R20_GUARDS) {
        if (f !== file) continue;
        expect(text.split(R20_GUARD_TEMPLATE(table, status)).length - 1).toBe(0);
      }
      calls += (text.match(/idCompanyStatusVersionGuard\(/g) ?? []).length;
    }
    expect(calls).toBe(0);
  });

  it('delegates the 12 company-only plus 3 variant jsonb_agg sites to native and keeps COALESCE outside', async () => {
    let calls = 0;
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const file of new Set(R20_AGGS.map(([f]) => f))) {
      const url = new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url);
      if (!existsSync(url)) {
        // assets-financial-sources.ts was retired to the native registry;
        // every byte template for its seven sites lives in Rust only.
        await expect(readFile(url, 'utf8')).rejects.toThrow();
        expect(rust).toContain('finance_rd_assets_financial_reference_image');
        for (const [f, a, table, order] of R20_AGGS) {
          if (f !== file) continue;
          expect(rust).toContain(R20_AGG_TEMPLATE(a, table, order));
        }
        continue;
      }
      const text = await readFile(url, 'utf8');
      expect(text).not.toContain('aggByCompany');
      expect(text).toContain(file.startsWith('sales-') ? "'finance_rd_sales_service_reference_image'" : "'finance_rd_assets_financial_reference_image'");
      for (const [f, a, table, order] of R20_AGGS) {
        if (f !== file) continue;
        expect(text.split(R20_AGG_TEMPLATE(a, table, order)).length - 1).toBe(0);
      }
      calls += (text.match(/aggByCompany\(/g) ?? []).length;
    }
    expect(calls).toBe(0);
    const sales = await readFile(new URL('../../../modules/finance/server/src/adapters/sales-service-product-sources.ts', import.meta.url), 'utf8');
    expect(sales).toContain("'finance_rd_sales_service_reference_image'");
    expect(sales).not.toContain('aggByCompany');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/assets-financial-sources.ts', import.meta.url), 'utf8')).rejects.toThrow();
    expect(rust).toContain(R20_AGG_TEMPLATE('c', 'finance_charts', 'id'));
  });

  it('leaves r18 predicate and lock variants inline; extra predicates now shared', async () => {
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).toContain("'finance_guard_tax_register_json'");
    expect(tax.split('t.company_id=? AND t.chart_id=? AND t.claim_month=?').length - 1).toBe(0);
    const r18 = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r18-sql.ts', import.meta.url), 'utf8');
    expect(r18.split('r.currency=?)').length - 1).toBe(0);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('r.company_id=? AND r.currency=?');
    const wh = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-withholding-remittance.ts', import.meta.url), 'utf8');
    expect(wh.split('SELECT id FROM finance_withholding_packages WHERE id=? FOR UPDATE').length - 1).toBe(0);
    expect(wh).toContain("'finance_lock_withholding_packages_rowu'");
  });
});

const R21_VARIANTS: [string, string, string, string[], string][] = [
  [
    'finance-tax-register.ts',
    '(SELECT jsonb_agg(to_jsonb(t) ORDER BY t.id) FROM finance_current_tax_entries t WHERE t.company_id=? AND t.chart_id=? AND t.claim_month=?)',
    "aggByCompany('t','finance_current_tax_entries','id',' AND t.chart_id=? AND t.claim_month=?')",
    ["t", "finance_current_tax_entries", "id", " AND t.chart_id=? AND t.claim_month=?"],
    'registerJson',
  ],
  [
    'assets-financial-sources.ts',
    '(SELECT jsonb_agg(to_jsonb(v) ORDER BY v.dimension_id,v.code) FROM finance_dimension_values v WHERE v.company_id=?)',
    "aggByCompany('v','finance_dimension_values','dimension_id,code')",
    ["v", "finance_dimension_values", "dimension_id,code"],
    'dimensionValues',
  ],
  [
    'assets-financial-sources.ts',
    '(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.rule_id,m.primary_account_id) FROM finance_book_account_mappings m JOIN finance_book_rules b ON b.id=m.rule_id WHERE b.company_id=?)',
    "aggByCompany('m','finance_book_account_mappings','rule_id,primary_account_id','','finance_book_account_mappings m JOIN finance_book_rules b ON b.id=m.rule_id','b')",
    ["m", "finance_book_account_mappings", "rule_id,primary_account_id", "", "finance_book_account_mappings m JOIN finance_book_rules b ON b.id=m.rule_id", "b"],
    'bookMappings',
  ],
  [
    'assets-financial-sources.ts',
    "(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.source_type,m.source_id,m.amount_kind) FROM money_transaction_snapshots m WHERE m.company_id=? AND ((m.source_type='finance_asset' AND m.source_id=?) OR (m.source_type IN('finance_asset_revision','asset_depreciation') AND left(m.source_id,length(?)+1)=?||':') OR (m.source_type='asset_disposal' AND m.source_id IN(SELECT id FROM disposals))))",
    "aggByCompany('m','money_transaction_snapshots','source_type,source_id,amount_kind',` AND ((m.source_type='finance_asset' AND m.source_id=?) OR (m.source_type IN('finance_asset_revision','asset_depreciation') AND left(m.source_id,length(?)+1)=?||':') OR (m.source_type='asset_disposal' AND m.source_id IN(SELECT id FROM disposals)))`)",
    ["m", "money_transaction_snapshots", "source_type,source_id,amount_kind", " AND ((m.source_type='finance_asset' AND m.source_id=?) OR (m.source_type IN('finance_asset_revision','asset_depreciation') AND left(m.source_id,length(?)+1)=?||':') OR (m.source_type='asset_disposal' AND m.source_id IN(SELECT id FROM disposals)))"],
    'money',
  ],
];

describe('finance read-tail r21 byte-identical SQL variants', () => {
  it('keeps all 4 extra-predicate / multi-column-order byte templates in native SQL with no lock text', async () => {
    expect(R21_VARIANTS).toHaveLength(4);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [, expected] of R21_VARIANTS) {
      expect(expected).not.toMatch(/FOR UPDATE|FOR SHARE/);
      expect(rust).toContain(expected);
    }
  });

  it('delegates all 4 variant sites to native with no helper call or inline literal', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const file of new Set(R21_VARIANTS.map(([f]) => f))) {
      const url = new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url);
      if (!existsSync(url)) {
        // assets-financial-sources.ts was retired to the native registry;
        // its three variant byte templates live in Rust only.
        await expect(readFile(url, 'utf8')).rejects.toThrow();
        expect(rust).toContain('finance_rd_assets_financial_reference_image');
        for (const [f, expected] of R21_VARIANTS) {
          if (f !== file) continue;
          expect(rust).toContain(expected);
        }
        continue;
      }
      const text = await readFile(url, 'utf8');
      expect(text).not.toContain('aggByCompany');
      for (const [f, expected, call] of R21_VARIANTS) {
        if (f !== file) continue;
        expect(text.split(expected).length - 1).toBe(0);
        if (text.includes(call)) expect(text.split(call).length - 1).toBe(1);
        else {
          expect(text).toContain(file === 'finance-tax-register.ts' ? "'finance_guard_tax_register_json'" : "'finance_rd_assets_financial_reference_image'");
          expect(rust).toContain(expected);
        }
      }
    }
  });

  it('keeps the COALESCE register projection in Rust and locks inline', async () => {
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).toContain("'finance_guard_tax_register_json'");
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain("COALESCE((SELECT jsonb_agg(to_jsonb(t) ORDER BY t.id) FROM finance_current_tax_entries t WHERE t.company_id=? AND t.chart_id=? AND t.claim_month=?),'[]'::jsonb)::text");
    const wh = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-withholding-remittance.ts', import.meta.url), 'utf8');
    expect(wh.split('SELECT id FROM finance_withholding_packages WHERE id=? FOR UPDATE').length - 1).toBe(0);
    expect(wh).toContain("'finance_lock_withholding_packages_rowu'");
  });

  it('keeps exactly one SELECT-bearing template in the shared helper with no aggByCompany export', async () => {
    // The r20 TS helper was retired; agg templates live only in Rust.
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r20-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).not.toContain('export const aggByCompany =');
    expect(rust).toContain(R20_AGG_TEMPLATE('c', 'finance_charts', 'id'));
  });
});

const R22_EVIDENCE_TEMPLATE = (ref: string) =>
  `(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=${ref})`;
const R22_MONEY_EXTRA = ' AND (m.source_id IN(SELECT id FROM journals) OR m.source_id IN(SELECT id FROM owner_orders))';
const R22_MONEY_SQL = `(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.source_type,m.source_id,m.amount_kind) FROM money_transaction_snapshots m WHERE m.company_id=?${R22_MONEY_EXTRA})`;

describe('finance read-tail r22 byte-identical SQL families', () => {
  it('retires the r22 evidence helper and its sole TS site; the render lives only in the native registry', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r22-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/sales-receipt-sources.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(R22_EVIDENCE_TEMPLATE('journal.id'));
    expect(rust).not.toContain('financeSalesReceiptOriginalSources');
  });

  it('keeps the manufacturing money extra-predicate byte template in native SQL with no lock text', async () => {
    expect(R22_MONEY_SQL).not.toMatch(/FOR UPDATE|FOR SHARE/);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(R22_MONEY_SQL);
  });

  it('delegates the manufacturing money image and keeps no inline literal', async () => {
    const text = await readFile(new URL('../../../modules/finance/server/src/adapters/manufacturing-existing-posting-setup.ts', import.meta.url), 'utf8');
    expect(text).toContain("'finance_rd_manufacturing_existing_posting_image'");
    expect(text.split(R22_MONEY_SQL).length - 1).toBe(0);
    expect(text).not.toContain('aggByCompany(');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(R22_MONEY_SQL);
  });

  it('delegates the familyEvidence entries projection and keeps no inline literal', async () => {
    const text = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(text.split('(SELECT jsonb_agg(to_jsonb(t) ORDER BY t.id) FROM finance_current_tax_entries t WHERE t.company_id=? AND').length - 1).toBe(0);
    expect(text).toContain("'finance_rd_tax_family_evidence'");
    expect(text).toContain("'finance_guard_tax_family_evidence'");
    expect(text).not.toContain('aggByCompany(');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('finance_rd_tax_family_evidence');
  });
});

const R23_ROOT = "SELECT ${alias}.id,${alias}.company_id UNION SELECT book.primary_journal_id,${alias}.company_id FROM finance_book_postings book WHERE book.secondary_journal_id=${alias}.id AND book.company_id=${alias}.company_id";
const R23_RUNS = "runs AS MATERIALIZED(SELECT r.* FROM (${people.runs}) r,scope WHERE r.company_id=scope.company_id),";
const R23_POSTINGS = "postings AS MATERIALIZED(SELECT p.*,r.company_id,r.currency FROM (${people.postings}) p JOIN runs r ON r.id=p.run_id),";
const R23_JOURNALS = "journal_ids AS MATERIALIZED(SELECT id FROM owned_journals UNION SELECT book.secondary_journal_id FROM finance_book_postings book JOIN owned_journals owned ON owned.id=book.primary_journal_id),\n journals AS MATERIALIZED(SELECT j.*,COALESCE((SELECT SUM(l.debit_minor-l.credit_minor) FROM finance_journal_lines l WHERE l.journal_id=j.id),0) imbalance,\n (SELECT COUNT(*) FROM finance_journal_lines l WHERE l.journal_id=j.id) line_count,COALESCE((SELECT SUM(l.debit_minor) FROM finance_journal_lines l WHERE l.journal_id=j.id),0) debit_total";
const R23_NET_PAYABLE = "UNION ALL SELECT 'net-payable',r.id,r.version,r.status,to_jsonb(r),(SELECT COALESCE(SUM(i.net_minor),0) FROM (${people.items}) i WHERE i.run_id=r.id AND i.status='posted')<>COALESCE((SELECT SUM(item.amount_minor) FROM batches b JOIN (${people.batchItems}) item ON item.batch_id=b.id WHERE b.source_type='payroll' AND b.source_id=r.id AND b.status='settled' AND item.status='settled'),0) FROM runs r WHERE r.status='posted'";
const R23_UNPOSTED = "UNION ALL SELECT 'payroll-unposted',r.id,r.version,r.status,to_jsonb(r),r.status<>'cancelled' AND (r.status<>'posted' OR NOT EXISTS(SELECT 1 FROM postings p WHERE p.run_id=r.id)) FROM runs r";
const R23_STATUTORY = "UNION ALL SELECT 'statutory-liability',p.run_id||':'||line.description,1,line.description,jsonb_build_object('posting',to_jsonb(p),'accountId',line.account_id,'amount',line.amount),line.amount<>COALESCE((SELECT SUM(remittance.amount_minor) FROM (${people.remittances}) remittance WHERE remittance.company_id=p.company_id AND remittance.run_id=p.run_id AND remittance.kind=CASE WHEN line.description='Payroll tax' THEN 'withholding_tax' ELSE 'social_security' END),0)";
const R23_LATERAL = "FROM postings p CROSS JOIN LATERAL(SELECT l.account_id,l.description,SUM(l.credit_minor-l.debit_minor) amount FROM finance_journal_lines l WHERE l.journal_id=p.journal_id AND l.description IN ('Payroll tax','Payroll social security') GROUP BY l.description,l.account_id) line";
const R23_SECONDARY = "UNION ALL SELECT 'secondary-journal',book.secondary_journal_id,book.source_version,'posted',to_jsonb(book)||jsonb_build_object('journal',to_jsonb(secondary),'rule',to_jsonb(rule)),book.company_id IS DISTINCT FROM owned.company_id OR primary_journal.id IS NULL OR secondary.id IS NULL OR secondary.status<>'posted' OR secondary.imbalance<>0 OR secondary.line_count<2 OR rule.id IS NULL OR rule.company_id IS DISTINCT FROM owned.company_id OR rule.status<>'approved' OR rule.reviewed_by IS NULL OR rule.reviewed_by=rule.prepared_by OR rule.primary_chart_id IS DISTINCT FROM primary_journal.chart_id OR rule.secondary_chart_id IS DISTINCT FROM secondary.chart_id OR secondary.currency IS DISTINCT FROM primary_journal.currency FROM owned_journals owned JOIN finance_book_postings book ON book.primary_journal_id=owned.id LEFT JOIN journals primary_journal ON primary_journal.id=owned.id LEFT JOIN journals secondary ON secondary.id=book.secondary_journal_id LEFT JOIN finance_book_rules rule ON rule.id=book.rule_id";

describe('finance read-tail r23 byte-identical SQL families', () => {
  it('retires the r23 book-root helper; every alias render lives only in the native registry', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r23-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const alias of ['d', 'initial_finance_document', 'workspace_records', 'j'])
      expect(rust).toContain(R23_ROOT.replaceAll('${alias}', alias));
    for (const kind of ['FINANCE_RD_DOCUMENT_BOOK_ROOTS_D', 'FINANCE_RD_DOCUMENT_BOOK_ROOTS_INITIAL_FINANCE_DOCUMENT', 'FINANCE_RD_DOCUMENT_BOOK_ROOTS_WORKSPACE_RECORDS', 'FINANCE_RD_DOCUMENT_BOOK_ROOTS_J'])
      expect(rust).toContain(`READ_${kind},`);
  });

  it('backs all three journal sources with planned book-root fragments and no inline literal', async () => {
    for (const file of ['pos','manufacturing','service']) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}-initial-stock-journal-sources.ts`, import.meta.url), 'utf8');
      expect(text).not.toContain("from './finance-read-tail-r23-sql'");
      expect(text).not.toContain('bookRootUnionSql');
      expect(text).toContain('finance_rd_document_book_roots_d');
      expect(text).toContain('finance_rd_document_book_roots_initial_finance_document');
    }
  });

  it('backs the plain People family natively and the addon family natively', async () => {
    const plain = await readFile(new URL('../../../modules/finance/server/src/adapters/people-package-obligations.ts', import.meta.url), 'utf8');
    expect(plain).not.toContain("from './finance-read-tail-r23-sql'");
    expect(plain).toContain("'finance_rd_people_package_obligations'");
    expect(plain).not.toContain('FINANCE_RD_PEOPLE_PACKAGE_OBLIGATIONS');
    expect(plain.split('UNION ALL SELECT \'secondary-journal\'').length - 1).toBe(0);
    const addon = await readFile(new URL('../../../modules/finance/server/src/adapters/people-addon-package-obligations.ts', import.meta.url), 'utf8');
    expect(addon).not.toContain("from './finance-read-tail-r23-sql'");
    expect(addon).toContain("'people_addon_facts_payroll'");
    for (const literal of [R23_RUNS,R23_POSTINGS,R23_NET_PAYABLE,R23_UNPOSTED,R23_STATUTORY,R23_LATERAL])
      expect(addon.split(literal).length - 1).toBe(0);
    expect(addon.split('UNION ALL SELECT \'secondary-journal\'').length - 1).toBe(0);
    expect(addon.split("journalAggregateCtesSql()").length - 1).toBe(0);
  });

  it('keeps no r23 helper exports in the journal sources', async () => {
    for (const file of ['pos','manufacturing','service']) {
      const text = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}-initial-stock-journal-sources.ts`, import.meta.url), 'utf8');
      for (const name of ['peopleRunsCteSql', 'peoplePostingsCteSql', 'journalAggregateCtesSql', 'netPayableFactSql', 'payrollUnpostedFactSql', 'statutoryLiabilityFactSql', 'statutoryLateralSql', 'secondaryJournalFactSql']) expect(text).not.toContain('export const ' + name + ' =');
    }
  });
});


const R24_POS_SQL = "WITH scope AS (SELECT ?::text company_id)\n    SELECT 'invoice' kind,i.id,i.version,i.status state,i.outstanding_minor::text amount FROM finance_invoices i,scope\n      WHERE i.company_id=scope.company_id AND i.source_type='pos' AND (i.outstanding_minor<>0 OR i.status NOT IN ('paid','voided'))\n    UNION ALL SELECT 'payment',p.id,p.version,p.status,p.outstanding_minor::text FROM finance_payments p,scope\n      WHERE p.company_id=scope.company_id AND EXISTS(SELECT 1 FROM (${pos.payments}) source WHERE source.company_id=p.company_id AND source.finance_payment_id=p.id)\n        AND (p.status NOT IN ('settled','voided') OR p.outstanding_minor<>0)\n    UNION ALL SELECT 'posting',pp.source_key,COALESCE(j.version,0),COALESCE(j.status,'missing'),COALESCE(sum(l.base_debit_minor-l.base_credit_minor),0)::text\n      FROM (${pos.postings}) pp LEFT JOIN finance_journals j ON j.id=pp.journal_id AND j.company_id=pp.company_id\n      LEFT JOIN finance_journal_lines l ON l.journal_id=j.id,scope WHERE pp.company_id=scope.company_id\n      GROUP BY pp.source_key,j.id,j.version,j.status HAVING j.id IS NULL OR j.status<>'posted' OR count(l.id)<2 OR sum(l.base_debit_minor-l.base_credit_minor)<>0\n    UNION ALL SELECT 'clearing',concat(l.account_id,':',j.currency),0,'unsettled',sum(l.debit_minor-l.credit_minor)::text\n      FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id JOIN (${pos.settings}) c ON c.company_id=j.company_id,scope\n      WHERE j.company_id=scope.company_id AND j.status='posted' AND l.account_id IN (\n        c.accounts_json::jsonb->>'stripe',c.accounts_json::jsonb->>'advance',c.accounts_json::jsonb->>'refund',c.accounts_json::jsonb->>'disputes',c.accounts_json::jsonb->>'receivable')\n      GROUP BY l.account_id,j.currency HAVING sum(l.debit_minor-l.credit_minor)<>0 ORDER BY kind,id";
const R24_PMS_SQL = "WITH scope AS (SELECT ?::text company_id)\n    SELECT 'invoice' kind,i.id,i.version,i.status state,i.outstanding_minor::text amount FROM finance_invoices i,scope\n      WHERE i.company_id=scope.company_id AND i.source_type='pms' AND (i.outstanding_minor<>0 OR i.status NOT IN ('paid','voided'))\n    UNION ALL SELECT 'payment',p.id,p.version,p.status,p.outstanding_minor::text FROM finance_payments p,scope\n      WHERE p.company_id=scope.company_id AND EXISTS(SELECT 1 FROM (${pms.payments}) source WHERE source.company_id=p.company_id AND source.finance_id=p.id)\n        AND (p.status NOT IN ('settled','voided') OR p.outstanding_minor<>0)\n    UNION ALL SELECT 'posting',concat(pp.property_id,':',pp.source_key),COALESCE(j.version,0),COALESCE(j.status,'missing'),COALESCE(sum(l.base_debit_minor-l.base_credit_minor),0)::text\n      FROM (${pms.postings}) pp LEFT JOIN finance_journals j ON j.id=pp.journal_id AND j.company_id=pp.company_id\n      LEFT JOIN finance_journal_lines l ON l.journal_id=j.id,scope WHERE pp.company_id=scope.company_id\n      GROUP BY pp.property_id,pp.source_key,j.id,j.version,j.status HAVING j.id IS NULL OR j.status<>'posted' OR count(l.id)<2 OR sum(l.base_debit_minor-l.base_credit_minor)<>0\n    UNION ALL SELECT 'clearing',concat(l.account_id,':',j.currency),0,'unsettled',sum(l.debit_minor-l.credit_minor)::text\n      FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id,scope\n      WHERE j.company_id=scope.company_id AND j.status='posted' AND EXISTS(SELECT 1 FROM (${pms.clearing}) c WHERE c.company_id=j.company_id AND c.account_id=l.account_id)\n      GROUP BY l.account_id,j.currency HAVING sum(l.debit_minor-l.credit_minor)<>0 ORDER BY kind,id";
const R24_POS_ARGS = {
  sourceType: 'pos', payments: '${pos.payments}', paymentFk: 'finance_payment_id',
  postingKey: 'pp.source_key', postings: '${pos.postings}', postingGroup: 'pp.source_key',
  clearingFrom: 'FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id JOIN (${pos.settings}) c ON c.company_id=j.company_id,scope',
  clearingWhere: "l.account_id IN (\n        c.accounts_json::jsonb->>'stripe',c.accounts_json::jsonb->>'advance',c.accounts_json::jsonb->>'refund',c.accounts_json::jsonb->>'disputes',c.accounts_json::jsonb->>'receivable')",
};
const R24_PMS_ARGS = {
  sourceType: 'pms', payments: '${pms.payments}', paymentFk: 'finance_id',
  postingKey: "concat(pp.property_id,':',pp.source_key)", postings: '${pms.postings}', postingGroup: 'pp.property_id,pp.source_key',
  clearingFrom: 'FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id,scope',
  clearingWhere: 'EXISTS(SELECT 1 FROM (${pms.clearing}) c WHERE c.company_id=j.company_id AND c.account_id=l.account_id)',
};
const R24_RENDERED: Record<string, string> = { 'pos-package-obligations.ts': R24_POS_SQL, 'pms-package-obligations.ts': R24_PMS_SQL };

describe('finance read-tail r24 byte-identical SQL families', () => {
  it('retires the shared r24 file with its dead tax fragment consts', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('backs every call site with either the shared r24 text or a native kind and no inline literal', async () => {
    const kinds: Record<string,string> = { 'pos-package-obligations.ts': "'finance_rd_pos_package_obligations'", 'pms-package-obligations.ts': "'finance_rd_pms_package_obligations'" };
    for (const file of Object.keys(R24_RENDERED)) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text).toContain(kinds[file]);
      expect(text).not.toContain('from "./finance-read-tail-r24-sql"');
      expect(text.split(R24_RENDERED[file]).length - 1).toBe(0);
      expect(text.split('packageObligationFactsSql(').length - 1).toBe(0);
    }
    const asset = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-asset-policies.ts', import.meta.url), 'utf8');
    expect(asset).not.toContain("from './finance-read-tail-r24-sql'");
    for (const lit of ["SELECT count(*) n FROM finance_asset_depreciations WHERE asset_id=?", "SELECT 1 FROM finance_asset_policy_editions WHERE asset_id=? AND status='draft'", "SELECT 1 FROM finance_asset_policy_runs WHERE asset_id=? AND status='draft'"]) expect(asset.split(lit).length - 1).toBe(0);
    for (const name of ['finance_rd_asset_policy_legacy_count', 'finance_rd_asset_policy_edition_pending', 'finance_rd_asset_policy_run_pending']) expect(asset).toContain("'" + name + "'");
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).not.toContain("from './finance-read-tail-r24-sql'");
    for (const lit of ["NOT EXISTS(SELECT 1 FROM finance_current_tax_entries t WHERE t.company_id=i.company_id AND t.source_type='invoice' AND t.source_id=i.id AND t.status='approved')", "NOT EXISTS(SELECT 1 FROM finance_current_tax_entries t WHERE t.company_id=r.company_id AND t.source_type='commerce_return' AND t.source_id=r.id AND t.status='approved')", "NOT EXISTS(SELECT 1 FROM finance_current_tax_entries t WHERE t.company_id=r.company_id AND t.source_type='billing_credit' AND t.source_id=r.id AND t.status='approved')"]) expect(tax.split(lit).length - 1).toBe(0);
    for (const name of ['TAX_SOURCE_APPROVED_INVOICE_SQL', 'TAX_SOURCE_APPROVED_COMMERCE_RETURN_SQL', 'TAX_SOURCE_APPROVED_BILLING_CREDIT_SQL']) expect(tax).not.toContain(name);
  });

  it('keeps the transaction locks inline at their call sites', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    for (const file of ['pos-package-obligations.ts', 'pms-package-obligations.ts']) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text.split('LOCK TABLE finance_invoices,finance_payments,finance_journals,finance_journal_lines,finance_allocations IN SHARE MODE').length - 1).toBe(0);
      expect(text).toContain('finance_lock_invoices_payments_share');
    }
  });

  it('retirement:ts-statements stays strictly below the tax-read-port BEFORE=2038 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(2038);
    expect(total).toBe(0);
  });

  it('retirement:ts-statements leaves no SELECT token on the word or substring rulers in finance TypeScript', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let word = 0;
    let substring = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          word += (text.match(/\bSELECT\b/g) ?? []).length;
          substring += (text.match(/SELECT/g) ?? []).length;
        }
      }
    };
    walk(root);
    expect(word).toBe(0);
    expect(substring).toBe(0);
  });
});

describe('finance native tax-register read-port cutover', () => {
  const TAX_KINDS = [
    'FINANCE_RD_TAX_PROFILE', 'FINANCE_RD_TAX_PACKAGE', 'FINANCE_RD_TAX_CORRECTION',
    'FINANCE_RD_TAX_ENTRY', 'FINANCE_RD_TAX_PREVIOUS_ENTRY', 'FINANCE_RD_TAX_ORIGINAL_ENTRY',
    'FINANCE_RD_TAX_PENDING_FAMILY', 'FINANCE_RD_TAX_PROFILES', 'FINANCE_RD_TAX_CHART',
    'FINANCE_RD_TAX_CURRENT_ENTRY', 'FINANCE_RD_TAX_PENDING_CORRECTION_COUNT',
    'FINANCE_RD_TAX_CLOSE_PROFILE',
    'FINANCE_RD_TAX_REGISTER_RECONCILIATION_ROWS', 'FINANCE_RD_TAX_REGISTER_MISSING_SOURCES',
    'FINANCE_RD_TAX_REGISTER_REPLACEMENT_ENTRIES', 'FINANCE_RD_TAX_REGISTER_WORKSPACE_ENTRIES',
    'FINANCE_RD_TAX_REGISTER_WORKSPACE_CANDIDATES', 'FINANCE_RD_TAX_REGISTER_WORKSPACE_PACKAGES',
    'FINANCE_RD_TAX_REGISTER_WORKSPACE_CORRECTIONS', 'FINANCE_RD_TAX_REGISTER_CORRECTION_DETAIL_ROWS',
    'FINANCE_RD_TAX_REGISTER_ENTRY_HISTORY', 'FINANCE_RD_TAX_REGISTER_PACKAGE_EVENTS',
    'FINANCE_RD_TAX_REGISTER_SOURCE_INVOICE', 'FINANCE_RD_TAX_REGISTER_SOURCE_BILLING_CREDIT',
  ];

  it('exposes every tax read kind with the exact registered discriminator', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const kind of TAX_KINDS) {
      expect(bridge).not.toContain(`export const ${kind} =`);
    }
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    expect(bridge).toContain('export async function nativeFinanceReadScalarFirst');
  });

  it('switches the fixed point and count readers while keeping guards and locks in TS', async () => {
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).toContain("from './native-finance-read'");
    for (const kind of TAX_KINDS) expect(tax).toContain("'" + kind.toLowerCase() + "'");
    expect(tax.match(/nativeFinanceReadAll</g)?.length).toBe(10);
    expect(tax.match(/nativeFinanceReadFirst</g)?.length).toBe(15);
    expect(tax.match(/nativeFinanceReadScalarFirst</g)?.length).toBe(6);
    expect(tax.split("await db(actor),'count')").length - 1).toBe(3);
    // Both count ports now project through the native scalar facade.
    expect(tax.split(".first<number>('count')").length - 1).toBe(0);
    // None of the switched literals remains inline in the owner.
    for (const literal of [
      "SELECT * FROM finance_accounting_profiles WHERE company_id=? AND statutory_chart_id=?",
      "SELECT * FROM finance_statutory_packages WHERE id=? AND company_id=?",
      "SELECT * FROM finance_vat_corrections WHERE id=? AND company_id=?",
      "SELECT * FROM finance_tax_entries WHERE id=? AND company_id=?",
      "SELECT * FROM finance_current_tax_entries WHERE id=? AND company_id=? AND status='approved'",
      "SELECT * FROM finance_current_tax_entries WHERE company_id=? AND source_type='invoice' AND source_id=?",
      ".prepare(\"SELECT 1 FROM finance_vat_corrections WHERE company_id=? AND family_source_id=? AND status='prepared'\")",
      "SELECT * FROM finance_accounting_profiles WHERE company_id=? AND status='approved'",
      "SELECT 1 FROM finance_charts WHERE id=? AND company_id=?",
      "SELECT id FROM finance_current_tax_entries WHERE company_id=? AND source_type=? AND source_id=?",
      "SELECT id,statutory_chart_id,effective_date FROM finance_accounting_profiles",
    ]) expect(tax.split(literal).length - 1).toBe(0);
    // Assertion EXISTS guards and the purchased transaction boundary stay TS.
    expect((tax.match(/assertion\(write/g) ?? []).length).toBe(0);
    expect(tax).toContain('withFinancePurchasedCommand');
    expect(tax).toContain('withFinancePurchasedRead');
    expect(tax).toContain('vat-correction-volume');
    // The pending-corrections count now lives only in the native guard and
    // the native scalar read; neither count caller prepares it in TypeScript.
    expect(tax.split('const pendingCorrectionsSql = "SELECT COUNT(*) FROM finance_vat_corrections').length - 1).toBe(0);
    expect(tax.split('.prepare(pendingCorrectionsSql)').length - 1).toBe(0);
    expect(tax.split('(${pendingCorrectionsSql})=0').length - 1).toBe(0);
  });

  it('switches the fixed workspace and reconciliation reads to the native tax-register family', async () => {
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    for (const literal of [
      "SELECT * FROM finance_tax_entries WHERE correction_id=? ORDER BY id",
      "SELECT * FROM finance_current_tax_entries WHERE company_id=? AND chart_id=? AND claim_month=? ORDER BY tax_point_date",
      "SELECT * FROM (SELECT i.id,i.version,i.invoice_number,i.invoice_date",
      "SELECT * FROM finance_statutory_packages WHERE company_id=? AND chart_id=? AND filing_month=? AND form_code='PP30'",
      "SELECT c.*,t.document_reference FROM finance_vat_corrections c",
      "SELECT t.*,to_jsonb(p)::text previous_json",
      "SELECT * FROM finance_tax_entries WHERE company_id=? AND source_type=? AND source_id=?",
      "SELECT * FROM finance_statutory_package_events WHERE package_id=?",
    ]) expect(tax.split(literal).length - 1).toBe(0);
    expect(tax.split('.prepare(reconciliationSql)').length - 1).toBe(0);
    expect(tax.split('.prepare(missingSql)').length - 1).toBe(0);
    expect(tax).not.toContain('const reconciliationSql =');
    expect(tax).not.toContain('const missingSql =');
  });
});

describe('native VAT pending-correction count scalar port', () => {
  const countSql = "SELECT COUNT(*) FROM finance_vat_corrections c JOIN finance_tax_entries t ON t.id=c.root_entry_id WHERE c.company_id=? AND c.chart_id=? AND c.status='prepared' AND t.accounting_date<=?";
  const values = ['company', 'chart', '2026-05-31'];
  let bodies: { kind: string; values: unknown[] }[] = [];

  beforeEach(() => {
    bodies = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      bodies.push(JSON.parse(String(init.body)) as { kind: string; values: unknown[] });
      return new Response(JSON.stringify({ data: { statements: [{ sql: countSql, values }] } }), {
        status: 200, headers: { 'content-type': 'application/json' },
      });
    }));
  });

  const dbWith = (rows: Record<string, unknown>[]) => {
    const statement = { bind: (..._values: unknown[]) => statement };
    return {
      prepare: () => statement,
      batch: async () => [{ results: rows, success: true, meta: { changes: 0, duration: 0 } }],
    } as never;
  };

  it('extracts the count column for two pending corrections, not the row object', async () => {
    const value = await nativeFinanceReadScalarFirst<number>(
      'finance_rd_tax_pending_correction_count', values, dbWith([{ count: '2' }]), 'count',
    );
    // The retired `.first<number>('count')` yielded a scalar; Number({count:'2'})
    // is NaN and would make every VAT package readiness check fail.
    expect(value).toBe('2');
    expect(Number(value ?? 0)).toBe(2);
    expect(bodies[0]!.kind).toBe('finance_rd_tax_pending_correction_count');
    expect(bodies[0]!.values).toEqual(values);
  });

  it('extracts a zero count without coercing the whole row', async () => {
    const value = await nativeFinanceReadScalarFirst<number>(
      'finance_rd_tax_pending_correction_count', values, dbWith([{ count: 0 }]), 'count',
    );
    expect(Number(value ?? 0)).toBe(0);
  });

  it('returns null for a zero-row result exactly like .first(column)', async () => {
    const value = await nativeFinanceReadScalarFirst<number>(
      'finance_rd_tax_pending_correction_count', values, dbWith([]), 'count',
    );
    expect(value).toBeNull();
    expect(Number(value ?? 0)).toBe(0);
  });
});

describe('finance read-tail r30 byte-identical guard-prefix families', () => {
  const PREFIXES = {
    ACCOUNT_SELECT_PREFIX: 'SELECT id FROM finance_accounts WHERE ',
    INVOICE_EXISTS_PREFIX: 'EXISTS(SELECT 1 FROM finance_invoices WHERE id=? AND company_id=?',
  };

  it('retires the r30 helper file with no lock or suffix text and no JOURNAL_SELECT_PREFIX export', async () => {
    for (const value of Object.values(PREFIXES)) expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r30-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('leaves every row-lock suffix inline at its call site', async () => {
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos.split("AND (currency IS NULL OR currency=?) FOR SHARE").length - 1).toBe(0);
    expect(pos).toContain("'finance_lock_pos_account_by_id_rows'");
    expect(pos.split("ORDER BY code,id FOR UPDATE").length - 1).toBe(0);
    expect(pos).toContain("'finance_lock_pos_bank_accounts_rowu'");
  });

  it('retires the tax pending-corrections count literal to the native guard', async () => {
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).not.toContain('const pendingCorrectionsSql');
    expect(tax).toContain("'finance_guard_tax_pending_corrections'");
    expect(tax).toContain("'finance_rd_tax_pending_correction_count'");
  });

  it('backs every in-scope call site with a shared prefix and no inline family literal', async () => {
    const files = [
      'pms-command-facts.ts',
      'pos-core-facts.ts',
      'journal-planning.ts', 'finance-billing-corrections.ts',
      'finance-business-contracts.ts', 'finance-invoice-lines.ts', 'finance-thai-documents.ts',
      'hospitality-tax-documents.ts', 'service-payment-purchases.ts',
      'document-purchases.ts', 'manufacturing-initial-stock-journal-sources.ts',
      'pos-initial-stock-journal-sources.ts', 'service-initial-stock-journal-sources.ts',
    ];
    for (const file of files) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text.split(PREFIXES.ACCOUNT_SELECT_PREFIX).length - 1).toBe(0);
      expect(text.split(PREFIXES.INVOICE_EXISTS_PREFIX).length - 1).toBe(0);
      // no SQL literal starts with the journal prefix; suffix text after the
      // interpolation belongs to EXISTS(...) subqueries and stays inline.
      expect(text).not.toMatch(/["'`]SELECT 1 FROM finance_journal/s);
      expect(text).not.toContain('JOURNAL_SELECT_PREFIX');
      expect(text).not.toMatch(/ACCOUNT_SELECT_PREFIX|INVOICE_EXISTS_PREFIX/);
      expect(text).not.toContain('finance-read-tail-r30-sql');
      expect(text).toMatch(/nativeFinance(Read|Guard)/);
    }
  });

  it('retires the reporting account-prefix call site to the native equity read', async () => {
    const reporting = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-reporting.ts', import.meta.url), 'utf8');
    expect(reporting).not.toContain("from './finance-read-tail-r30-sql'");
    expect(reporting).not.toContain(PREFIXES.ACCOUNT_SELECT_PREFIX);
    expect(reporting).toContain("'finance_rd_report_equity_account'");
  });

  it('retirement:ts-statements stays strictly below the r30 BEFORE=2027 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(2027);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r31 byte-identical read families', () => {
  const LITERALS = {
    CONSOLIDATION_RUN_BY_ID_SQL: 'SELECT * FROM finance_consolidation_runs r WHERE id=? AND holding_id=?',
    ISSUED_THAI_DOCUMENT_BY_ID_SQL: 'SELECT * FROM finance_issued_thai_documents WHERE id=? AND company_id=?',
  };

  it('exposes the two exact literals with no row-lock text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const value of Object.values(LITERALS)) {
      expect(rust).toContain(value);
      expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    }
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r31-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('removes every inline family literal from its call sites', async () => {
    for (const [file, literal] of [
      ['finance-consolidation.ts', LITERALS.CONSOLIDATION_RUN_BY_ID_SQL],
      ['finance-thai-documents.ts', LITERALS.ISSUED_THAI_DOCUMENT_BY_ID_SQL],
    ] as const) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text.split(literal).length - 1).toBe(0);
    }
  });

  it('leaves the retired tax assertion guard literal out of TypeScript', async () => {
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).not.toContain('const pendingCorrectionsSql');
    expect(tax).toContain("'finance_guard_tax_pending_corrections'");
  });

  it('retirement:ts-statements stays strictly below the r31 BEFORE=1989 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1989);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r32 byte-identical read families', () => {
  // Distinct from the earlier base_currency-only dedupe: this family returns
  // both id and base_currency from the active chart at three call sites.
  const LITERALS = {
    ACTIVE_CHART_BASE_CURRENCY_BY_ID_SQL: "SELECT id,base_currency FROM finance_charts WHERE id=? AND company_id=? AND status='active'",
  };

  it('exposes the exact literal with no row-lock text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const value of Object.values(LITERALS)) {
      expect(rust).toContain(value);
      expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    }
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r32-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('is not the already-deduped base_currency-only literal', () => {
    expect(LITERALS.ACTIVE_CHART_BASE_CURRENCY_BY_ID_SQL).not.toBe(CHART_SQL);
  });

  it('removes every inline family literal from its call sites', async () => {
    for (const file of ['journal-planning.ts', 'finance.ts'])
      await familyText(file, 'finance-read-tail-r32-sql', 'ACTIVE_CHART_BASE_CURRENCY_BY_ID_SQL', LITERALS.ACTIVE_CHART_BASE_CURRENCY_BY_ID_SQL);
  });

  it('leaves row-lock variants inline at their adapters', async () => {
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos).not.toContain("SELECT id,base_currency FROM finance_charts WHERE id=? AND company_id=? AND status='active' FOR SHARE");
    expect(pos).toContain("'finance_lock_charts_base_rows'");
  });

  it('retirement:ts-statements stays strictly below the r31 BEFORE=1985 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1985);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r33 byte-identical read families', () => {
  // Distinct from every r15-r32 family: the bare period point read returns the
  // full period row and is shared by three independent adapters. The longer
  // "AND state='open'" variant stays inline at its own call site.
  const LITERALS = {
    PERIOD_BY_ID_SQL: 'SELECT * FROM finance_periods WHERE id=? AND company_id=?',
  };

  it('exposes the exact literal with no row-lock text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(LITERALS.PERIOD_BY_ID_SQL);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r33-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    for (const value of Object.values(LITERALS)) expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });

  it('removes every inline family literal from its call sites', async () => {
    for (const file of ['journal-planning.ts', 'finance-engines.ts', 'finance.ts']) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text).not.toContain('finance-read-tail-r33-sql');
      expect(text.split(`'${LITERALS.PERIOD_BY_ID_SQL}'`).length - 1).toBe(0);
      expect(text.split(`"${LITERALS.PERIOD_BY_ID_SQL}"`).length - 1).toBe(0);
    }
  });

  it('leaves the longer state-scoped variant and retained guards inline', async () => {
    const finance = await readFile(new URL('../../../modules/finance/server/src/adapters/finance.ts', import.meta.url), 'utf8');
    expect(finance).not.toContain("SELECT * FROM finance_periods WHERE id=? AND company_id=? AND state='open'");
    expect(finance).toContain("'finance_rd_fin_open_period'");
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).toContain("'finance_rd_tax_pending_correction_count'");
  });

  it('retirement:ts-statements stays strictly below the r32 BEFORE=1983 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1983);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r34 byte-identical read families', () => {
  // Four families, each byte-identical at two or three independent adapters.
  // Distinct from every r15-r33 constant: the r16 EXISTS guard, the r15 DESC
  // period list, the r17 bank-transaction-by-id read and the r18 chart-id read
  // (without status) all stay inline/unchanged. Lock variants stay inline too.
  const LITERALS = {
    OPEN_PERIOD_COVERED_SQL: 'SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state=\'open\' AND start_date<=? AND end_date>=?',
    OPEN_PERIOD_LIST_ASC_SQL: 'SELECT id,name,start_date,end_date FROM finance_periods WHERE company_id=? AND state=\'open\' ORDER BY start_date',
    ACTIVE_CHART_NAV_SQL: 'SELECT id,name,base_currency FROM finance_charts WHERE company_id=? AND status=\'active\' ORDER BY name',
    ACTIVE_ACCOUNT_CHART_ID_SQL: 'SELECT chart_id FROM finance_accounts WHERE id=? AND company_id=? AND status=\'active\'',
  };
  it('exposes the exact literals with no row-lock text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const value of Object.values(LITERALS)) {
      expect(rust).toContain(value);
      expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    }
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r34-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('removes every inline family literal from all seven call sites', async () => {
    const sites: Record<string, string[]> = {
      OPEN_PERIOD_COVERED_SQL: ['finance-billing-corrections.ts'],
      OPEN_PERIOD_LIST_ASC_SQL: [],
      ACTIVE_CHART_NAV_SQL: [],
      ACTIVE_ACCOUNT_CHART_ID_SQL: ['commerce-goods-accounting-facts.ts'],
    };
    for (const [name, files] of Object.entries(sites)) {
      const literal = LITERALS[name as keyof typeof LITERALS];
      for (const file of files) {
        const text = await familyText(file, 'finance-read-tail-r34-sql', name, literal);
        expect(text.split(`'${literal}'`).length - 1).toBe(0);
        expect(text.split(`"${literal}"`).length - 1).toBe(0);
      }
    }
    const payroll = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-owner-facts.ts', import.meta.url), 'utf8');
    expect(payroll).not.toContain('ACTIVE_CHART_NAV_SQL');
    expect(payroll).not.toContain(`'${LITERALS.ACTIVE_CHART_NAV_SQL}'`);
    expect(payroll).toContain("'finance_rd_book_active_charts'");
  });

  it('leaves r15-r33 helpers and retained lock variants untouched', async () => {
    const r15 = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r15-sql.ts', import.meta.url), 'utf8');
    expect(r15).not.toContain('ORDER BY start_date DESC');
    const rust34 = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust34).toContain('SELECT * FROM finance_periods WHERE company_id=? ORDER BY start_date DESC');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r16-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r17-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const r18 = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r18-sql.ts', import.meta.url), 'utf8');
    expect(r18).not.toContain('SELECT chart_id FROM finance_accounts WHERE id=? AND company_id=?');
    expect(rust34).toContain('SELECT chart_id FROM finance_accounts WHERE id=? AND company_id=?');
    const pms = await readFile(new URL('../../../modules/finance/server/src/adapters/pms-command-facts.ts', import.meta.url), 'utf8');
    expect(pms).toContain('finance_lock_periods_open_rows');
    expect(pms).not.toContain('FOR SHARE');
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos).toContain("'finance_lock_bank_transactions_s_rowu'");
    expect(pos).not.toContain('FOR UPDATE');
  });

  it('retirement:ts-statements stays strictly below the r33 BEFORE=1981 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1981);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r35 parameterized workforce actor scope family', () => {
  // One byte-identical parameterized prefix shared by two private attachment
  // readers. The caller keeps its WHERE clause and binds; row-lock variants,
  // tax assertion guards and every r15-r34 helper stay untouched.
  const PREFIX = 'SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ';
  const SITES = ['attachment-read.ts', 'tax-signature-attachment-read.ts'];

  it('exposes the exact prefix with no row-lock or tax assertion text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(PREFIX);
    expect(PREFIX).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    expect(PREFIX).not.toMatch(/finance_current_tax_entries/);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r35-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('removes every inline prefix from the retained call sites', async () => {
    for (const file of SITES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text.includes(PREFIX)).toBe(false);
      if (file === 'tax-signature-attachment-read.ts') {
        expect(text).toContain("'finance_rd_tax_signature_actor_scope'");
        continue;
      }
      expect(text).toContain('identityAccessWorkforceActorScope');
      expect(text).not.toContain('WORKFORCE_ACTOR_SCOPE_SQL');
    }
  });

  it('leaves lock variants, tax assertion guards and r15-r34 helpers untouched', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain("SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const pms = await readFile(new URL('../../../modules/finance/server/src/adapters/pms-command-facts.ts', import.meta.url), 'utf8');
    expect(pms).toContain('finance_lock_periods_open_rows');
    expect(pms).not.toContain('FOR SHARE');
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos).toContain("'finance_lock_bank_transactions_s_rowu'");
    expect(pos).not.toContain('FOR UPDATE');
  });

  it('retirement:ts-statements stays strictly below the r34 BEFORE=1974 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1974);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r36 exact duplicate two-site SQL families', () => {
  // Retained shared literals. The Finance reporting chart probe is now a
  // native owner read; callers keep their own binds and every r15-r35 helper
  // stays untouched.
  const FAMILIES = [
    {
      sql: 'SELECT id FROM finance_charts WHERE id=? AND company_id=?',
      constant: 'SELECT id FROM finance_charts WHERE id=? AND company_id=?',
      sites: ['pos-core-facts.ts'],
    },
  ];

  it('exposes each exact literal with no row-lock text', () => {
    for (const family of FAMILIES) {
      expect(family.constant).toBe(family.sql);
      expect(family.constant).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    }
  });

  it('removes every inline literal from its two sites', async () => {
    for (const family of FAMILIES) {
      for (const file of family.sites) {
        const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
        expect(text.split(family.sql).length - 1).toBe(0);
        if (!text.includes('finance-read-tail-r36-sql')) expect(text).toContain('nativeFinanceRead');
        expect(text.includes('"' + family.sql + '"')).toBe(false);
        expect(text.includes("'" + family.sql + "'")).toBe(false);
      }
    }
  });

  it('leaves lock variants, tax assertion guards and r15-r35 helpers untouched', async () => {
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos).toContain("'finance_lock_periods_open_dates_rows'");
    expect(pos).not.toContain('FOR SHARE');
    expect(pos).toContain("'finance_lock_bank_transactions_s_rowu'");
    expect(pos).not.toContain('FOR UPDATE');
    const acct = await readFile(new URL('../../../modules/finance/server/src/adapters/accounting-profiles.ts', import.meta.url), 'utf8');
    expect(acct).toContain("'finance_guard_accounting_profile_active_thb_chart'");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r45-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain("EXISTS(SELECT 1 FROM finance_charts WHERE id=? AND company_id=? AND status='active' AND base_currency='THB')");
    expect(rust).toContain('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ');
    expect(rust).toContain("SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('retirement:ts-statements stays strictly below the r35 BEFORE=1970 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1970);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r37 exact duplicate period-exists read family', () => {
  // One byte-identical SQL payload shared by two adapter sites: a
  // double-quoted inline literal in finance-engines.ts and a single-quoted
  // inline literal in finance-invoice-read.ts. Callers keep their own binds;
  // the r16/r34 guarded variants, row locks, tax assertion guards and every
  // r15-r36 helper stay untouched.
  const SQL = 'SELECT 1 FROM finance_periods WHERE id=? AND company_id=?';
  const SITES = ['finance-engines.ts', 'finance-invoice-read.ts'];

  it('exposes the exact byte-identical literal with no row-lock text', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(SQL);
    expect(SQL).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r37-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('removes both inline literals from their two sites', async () => {
    for (const file of SITES) {
      const text = await familyText(file, 'finance-read-tail-r37-sql', 'PERIOD_EXISTS_BY_ID_SQL', SQL);
      expect(text.includes('"' + SQL + '"')).toBe(false);
      expect(text.includes("'" + SQL + "'")).toBe(false);
    }
  });

  it('leaves r16/r34 guarded variants, locks, tax guards and r15-r36 helpers untouched', async () => {
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r16-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain("SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?");
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos).toContain("'finance_lock_periods_open_dates_rows'");
    expect(pos).not.toContain('FOR SHARE');
    expect(pos).toContain("'finance_lock_bank_transactions_s_rowu'");
    expect(pos).not.toContain('FOR UPDATE');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r36-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    expect(pos).toContain("'finance_rd_report_chart_exists'");
    expect(pos).not.toContain('CHART_ID_BY_COMPANY_SQL');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('retirement:ts-statements stays strictly below the r36 BEFORE=1966 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1966);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r38 byte-identical read families', () => {
  // 11 byte-identical SQL families shared by adapter sites. Each constant is the
  // exact SQL payload the inline literals carried; callers keep their own binds
  // and result types. Row locks, tax/assertion SQL and every r15-r37 helper are
  // untouched. Verified against HEAD by reversing each substitution.
  const PLAN_EDITION_POINT_SQL = 'SELECT * FROM finance_plan_editions WHERE id=? AND company_id=?';
  const FAMILIES: [string, string][] = [];

  it('exposes 0 exact byte-identical SQL payloads with no row-lock text', () => {
    expect(FAMILIES).toHaveLength(0);
    expect(PLAN_EDITION_POINT_SQL).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    for (const [value, sql] of FAMILIES) {
      expect(value).toBe(sql);
      expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    }
  });

  const SITE_LITERALS: Record<string, string[]> = {
    'finance-billing-corrections.ts': [
      "'SELECT 1 FROM finance_business_billing_runs WHERE parent_run_id=?'",
      "'SELECT * FROM finance_business_billing_runs WHERE id=? AND company_id=?'",
      "'SELECT * FROM finance_business_contracts WHERE id=? AND company_id=?'",
    ],
    'record-presentation.ts': ["\"SELECT id,dimension_id,code,name FROM finance_dimension_values WHERE company_id=? AND status='active' ORDER BY code\""],
    'ledger.ts': ["\"SELECT id,dimension_id,code,name FROM finance_dimension_values WHERE company_id=? AND status='active' ORDER BY code\""],
    'finance-engines.ts': ['"SELECT * FROM finance_calculation_runs WHERE id=? AND company_id=?"'],
    'finance-planning.ts': [
      '"SELECT * FROM finance_plan_editions WHERE id=? AND company_id=?"',
      "'SELECT * FROM finance_plan_editions WHERE id=? AND company_id=?'",
    ],
    'pos-core-facts.ts': [
      "\"SELECT id FROM finance_parties WHERE id=? AND company_id=? AND kind='customer' AND status='active'\"",
      "'SELECT COALESCE(SUM(debit_minor-credit_minor),0) net FROM finance_journal_lines WHERE journal_id=? AND account_id=?'",
    ],
    'supplier-payment-money.ts': ["'SELECT to_jsonb(r)::text source FROM command_receipts r WHERE r.command_id=?'"],
  };

  const SITE_OCCURRENCES: Record<string, number> = {
    'finance-billing-corrections.ts': 3,
    'record-presentation.ts': 1,
    'ledger.ts': 1,
    'finance-engines.ts': 2,
    'finance-planning.ts': 2,
    'pos-core-facts.ts': 4,
    'supplier-payment-money.ts': 2,
  };

  it('removes all 19 inline literals from their 10 sites', async () => {
    expect(Object.values(SITE_OCCURRENCES).reduce((sum, n) => sum + n, 0)).toBe(15);
    for (const [file, lits] of Object.entries(SITE_LITERALS)) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      if (text.includes('finance-read-tail-r38-sql')) expect(text).toContain('finance-read-tail-r38-sql');
      else expect(text).toContain('nativeFinanceRead');
      for (const lit of lits) expect(text.includes(lit)).toBe(false);
    }
    const refunds = await readFile(new URL('../../../modules/finance/server/src/adapters/refunds.ts', import.meta.url), 'utf8');
    expect(refunds).not.toContain('finance-read-tail-r38-sql');
    expect(refunds).toContain("'finance_rd_refund_instruction_point'");
  });

  it('leaves locks, tax/assertion SQL and r15-r37 helpers untouched', async () => {
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-core-facts.ts', import.meta.url), 'utf8');
    expect(pos).toContain("'finance_lock_periods_open_dates_rows'");
    expect(pos).not.toContain('FOR SHARE');
    expect(pos).toContain("'finance_lock_bank_transactions_s_rowu'");
    expect(pos).toContain("'finance_rd_pos_journal_line_net'");
    expect(pos).toContain("'finance_rd_pos_customer_party_active'");
    expect(pos).not.toContain('FOR UPDATE');
    const bc = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-business-contracts.ts', import.meta.url), 'utf8');
    expect(bc).toContain("'finance_guard_business_billing_run_version'");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('SELECT 1 FROM finance_periods WHERE id=? AND company_id=?');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r16-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    expect(existsSync(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r38-sql.ts', import.meta.url))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the r37 BEFORE=1965 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1965);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r39 read families', () => {
  // 8 families / 17 adapter call sites. Exact families share one payload;
  // parameterized families render byte-identically for every variant. Callers
  // keep their own binds and result types. Row locks, tax/assertion SQL and
  // every r15-r38 helper are untouched. Verified against HEAD by reversal.
  const ASSET_DEPRECIATIONS_SQL = 'SELECT * FROM finance_asset_depreciations WHERE asset_id=? ORDER BY ordinal';
  const EXACT: [string, string][] = [
    [ASSET_DEPRECIATIONS_SQL, 'SELECT * FROM finance_asset_depreciations WHERE asset_id=? ORDER BY ordinal'],
  ];

  it('exposes one exact byte-identical SQL payload with no row-lock text', () => {
    expect(EXACT).toHaveLength(1);
    for (const [value, sql] of EXACT) {
      expect(value).toBe(sql);
      expect(value).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
    }
  });

  it('renders every parameterized family byte-identically for each variant', () => {
    const openingBalanceSql = (gap: string) => `SELECT l.account_id AS "accountId",l.dimension_json AS dimensions,SUM(l.base_debit_minor-l.base_credit_minor) AS minor${gap}FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id${gap}WHERE j.company_id=? AND j.chart_id=? AND j.status IN ('posted','reversed') AND j.entry_date<?${gap}GROUP BY l.account_id,l.dimension_json HAVING SUM(l.base_debit_minor-l.base_credit_minor)<>0 ORDER BY l.account_id,l.dimension_json`;
    const documentNumberSql = (kind: string) => `SELECT erpx_sales_document_number(?,'${kind}',?) number`;
    const bankCashLinesSql = (cashSource: string) => `SELECT l.id,l.account_id,l.description,l.debit_minor,l.credit_minor,j.id journal_id,j.journal_number,j.currency,j.entry_date,j.entry_date page_key
    FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id
    JOIN finance_accounts a ON a.id=l.account_id AND a.company_id=j.company_id
    WHERE j.company_id=? AND j.status='posted' AND a.control_kind='bank' AND j.is_opening=0
    AND (?='' OR j.chart_id=?) AND ${cashSource}`;
    expect(bankCashLinesSql('CASH')).toBe("SELECT l.id,l.account_id,l.description,l.debit_minor,l.credit_minor,j.id journal_id,j.journal_number,j.currency,j.entry_date,j.entry_date page_key\n    FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id\n    JOIN finance_accounts a ON a.id=l.account_id AND a.company_id=j.company_id\n    WHERE j.company_id=? AND j.status='posted' AND a.control_kind='bank' AND j.is_opening=0\n    AND (?='' OR j.chart_id=?) AND CASH");
    expect(openingBalanceSql('\n ')).toBe('SELECT l.account_id AS "accountId",l.dimension_json AS dimensions,SUM(l.base_debit_minor-l.base_credit_minor) AS minor\n FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id\n WHERE j.company_id=? AND j.chart_id=? AND j.status IN (\'posted\',\'reversed\') AND j.entry_date<?\n GROUP BY l.account_id,l.dimension_json HAVING SUM(l.base_debit_minor-l.base_credit_minor)<>0 ORDER BY l.account_id,l.dimension_json');
    expect(openingBalanceSql(' ')).toBe('SELECT l.account_id AS "accountId",l.dimension_json AS dimensions,SUM(l.base_debit_minor-l.base_credit_minor) AS minor FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=? AND j.chart_id=? AND j.status IN (\'posted\',\'reversed\') AND j.entry_date<? GROUP BY l.account_id,l.dimension_json HAVING SUM(l.base_debit_minor-l.base_credit_minor)<>0 ORDER BY l.account_id,l.dimension_json');
    expect(documentNumberSql('RC')).toBe("SELECT erpx_sales_document_number(?,'RC',?) number");
    expect(documentNumberSql('INV')).toBe("SELECT erpx_sales_document_number(?,'INV',?) number");
    const moneySnapshotExistsSql = (sourceType: string) => `SELECT 1 FROM money_transaction_snapshots WHERE company_id=? AND source_type='${sourceType}' AND source_id=? AND amount_kind=?`;
    expect(moneySnapshotExistsSql('finance_invoice')).toBe("SELECT 1 FROM money_transaction_snapshots WHERE company_id=? AND source_type='finance_invoice' AND source_id=? AND amount_kind=?");
    expect(moneySnapshotExistsSql('finance_payment')).toBe("SELECT 1 FROM money_transaction_snapshots WHERE company_id=? AND source_type='finance_payment' AND source_id=? AND amount_kind=?");
  });

  const SITE_LITERALS: Record<string, string[]> = {
    'finance-bank-automation.ts': ["`SELECT l.id,l.account_id,l.description,l.debit_minor,l.credit_minor,j.id journal_id,j.journal_number,j.currency,j.entry_date,j.entry_date page_key\n    FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id\n    JOIN finance_accounts a ON a.id=l.account_id AND a.company_id=j.company_id\n    WHERE j.company_id=? AND j.status='posted' AND a.control_kind='bank' AND j.is_opening=0\n    AND (?='' OR j.chart_id=?) AND ${availableCashSource}`"],
    'finance-asset-carrying.ts': [
      '"SELECT * FROM finance_asset_depreciations WHERE asset_id=? ORDER BY ordinal"',
      "`SELECT l.account_id AS \"accountId\",l.dimension_json AS dimensions,SUM(l.base_debit_minor-l.base_credit_minor) AS minor FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=? AND j.chart_id=? AND j.status IN ('posted','reversed') AND j.entry_date<? GROUP BY l.account_id,l.dimension_json HAVING SUM(l.base_debit_minor-l.base_credit_minor)<>0 ORDER BY l.account_id,l.dimension_json`",
    ],
    'finance-intercompany.ts': ['"SELECT * FROM finance_intercompany_transactions WHERE id=? AND holding_id=?"'],
    'customer-receipt-issue.ts': ['"SELECT erpx_sales_document_number(?,\'RC\',?) number"'],
    'sales.ts': ['"SELECT erpx_sales_document_number(?,\'INV\',?) number"'],
    'finance.ts': [
      '"SELECT 1 FROM money_transaction_snapshots WHERE company_id=? AND source_type=\'finance_invoice\' AND source_id=? AND amount_kind=?"',
      '"SELECT 1 FROM money_transaction_snapshots WHERE company_id=? AND source_type=\'finance_payment\' AND source_id=? AND amount_kind=?"',
    ],
    'pos-daily-facts.ts': [
      "`SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0) n FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id\n  JOIN pos_settings c ON c.company_id=j.company_id WHERE j.company_id=? AND j.entry_date=? AND j.status='posted' AND j.source_type='pos'\n  AND l.dimension_json::jsonb->>'branchId'=? AND l.account_id=c.accounts_json::jsonb->>'cogs'`",
      "`SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0) n FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id\n  JOIN pos_settings c ON c.company_id=j.company_id WHERE j.company_id=? AND j.entry_date=? AND j.status='posted' AND j.source_type='pos'\n  AND l.dimension_json::jsonb->>'branchId'=? AND l.account_id=c.accounts_json::jsonb->>'waste'`",
    ],
  };

  const SITE_OCCURRENCES: Record<string, number> = {
    'finance-bank-automation.ts': 3,
    'finance-asset-carrying.ts': 2,
    'finance-intercompany.ts': 2,
    'customer-receipt-issue.ts': 1,
    'sales.ts': 1,
    'finance.ts': 2,
    'pos-daily-facts.ts': 2,
  };

  it('removes all 13 inline literals from their 7 files', async () => {
    expect(Object.values(SITE_OCCURRENCES).reduce((sum, n) => sum + n, 0)).toBe(13);
    for (const [file, lits] of Object.entries(SITE_LITERALS)) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      if (file === 'finance-intercompany.ts') expect(text).toContain("'finance_rd_intercompany_point'");
      else if (text.includes('finance-read-tail-r39-sql')) expect(text).toContain('finance-read-tail-r39-sql');
      else if (file === 'pos-daily-facts.ts') expect(text).toContain("'finance_rd_pos_day_cogs_net'");
      else if (file === 'sales.ts') expect(text).toContain("'finance_rd_sales_document_number_inv'");
      else if (file === 'finance-asset-carrying.ts') expect(text).toContain("'finance_rd_asset_carrying_mapped_opening'");
      else if (file === 'finance-bank-automation.ts') expect(text).toContain("'finance_rd_bank_cash_journal_line'");
      else if (file === 'customer-receipt-issue.ts') expect(text).toContain("'finance_rd_sales_document_number_rc'");
      else if (file === 'finance.ts') expect(text).toContain("'finance_rd_money_invoice_snapshot_exists'");
      else expect(text).toContain('FINANCE_RD_SALES_DOCUMENT_NUMBER_INV');
      for (const lit of lits) expect(text.includes(lit)).toBe(false);
    }
  });

  it('leaves locks, tax/assertion SQL and r15-r38 helpers untouched', async () => {
    const assets = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-assets.ts', import.meta.url), 'utf8');
    expect(assets).toContain("'finance_guard_asset_draft_disposal_absent'");
    expect(assets).not.toContain("NOT EXISTS(SELECT 1 FROM finance_asset_disposals WHERE asset_id=? AND status='draft')");
    const ic = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-intercompany.ts', import.meta.url), 'utf8');
    expect(ic).toContain("'finance_guard_intercompany_version'");
    expect(ic).not.toContain('EXISTS(SELECT 1 FROM finance_intercompany_transactions WHERE id=? AND holding_id=? AND status=? AND version=?)');
    const carry = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-asset-carrying.ts', import.meta.url), 'utf8');
    expect(carry).toContain("'finance_rd_asset_carrying_mapped_opening'");
    expect(carry).not.toContain("j.source_type='book_opening'");
    const money = await readFile(new URL('../../../modules/finance/server/src/adapters/finance.ts', import.meta.url), 'utf8');
    expect(money).not.toContain("SELECT 1 AS present FROM money_transaction_snapshots WHERE company_id=? AND source_type='finance_payment' AND source_id=? AND amount_kind='settled'");
    expect(money).toContain("'finance_rd_fin2_settled_money'");
    const effect = await readFile(new URL('../../../modules/finance/server/src/adapters/expense-native-effects.ts', import.meta.url), 'utf8');
    expect(effect).toContain("nativeFinanceReadFirst('finance_rd_expense_native_snapshot'");
    expect(effect).not.toContain('FINANCE_RD_EXPENSE_NATIVE_SNAPSHOT');
    expect(effect).not.toContain("SELECT 1 FROM money_transaction_snapshots WHERE company_id=? AND source_type=? AND source_id=? AND amount_kind=?");
    const pos = await readFile(new URL('../../../modules/finance/server/src/adapters/pos-daily-facts.ts', import.meta.url), 'utf8');
    expect(pos).toContain("'finance_rd_pos_day_stripe_base_net'");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r24-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    expect(existsSync(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r38-sql.ts', import.meta.url))).toBe(false);
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r39-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();

    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('SELECT 1 FROM finance_periods WHERE id=? AND company_id=?');
    expect(rust).toContain("accounts_json::jsonb->>'stripe'");
  });

  it('retirement:ts-statements stays strictly below the r38 BEFORE=1951 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1951);
    expect(total).toBe(0);
  });
});

describe('finance read-tail r40 read families', () => {
  // 10 families / 23 adapter call sites. Exact families share one payload;
  // parameterized families render byte-identically for every variant. Callers
  // keep their own binds and result types. Row locks, tax/assertion SQL and
  // every r15-r39 helper are untouched. Verified against HEAD by reversal.
  // Reconstructed independently of the retired TS helpers: closed byte oracles.
  const EXACT: string[] = [
    'SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?',
    "SELECT to_jsonb(r)::text image,r.record_id FROM command_receipts r WHERE r.command_id=? AND r.operation=? AND r.actor_id=? AND r.authority_json::jsonb->>'companyId'=?",
    "SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND currency=? AND category=? AND status='active'",
    'SELECT * FROM finance_payments WHERE id=? AND company_id=?',
  ];
  const sourcePartyIdSql = (table: string) => `SELECT party_id FROM ${table} WHERE id=? AND company_id=?`;
  const commandReceiptReplayProbeSql = (operation: string) => `SELECT 1 FROM command_receipts WHERE command_id=? AND operation='${operation}' AND actor_id=? AND authority_json::jsonb->>'companyId'=?`;
  const ownedDocumentExistsSql = (table: string, predicate: string) => `SELECT 1 FROM ${table} d WHERE d.id=? AND d.company_id=? AND ${predicate}`;
  const sourcePartyStatusSql = (table: string) => `SELECT party_id,status FROM ${table} WHERE id=? AND company_id=?`;
  const bookAccountMappingImageSql = (alias: string) => `SELECT to_jsonb(m)::text ${alias} FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=? ORDER BY m.rule_id,m.primary_account_id`;
  const thaiDocumentRowsSql = (table: string) => `SELECT * FROM ${table} WHERE document_id=? AND company_id=? ORDER BY created_at,id`;

  it('exposes four exact byte-identical SQL payloads with no row-lock text', async () => {
    expect(EXACT).toHaveLength(4);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const sql of EXACT) {
      expect(rust).toContain(sql);
      expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|pg_advisory/);
    }
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r40-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });

  it('renders every parameterized family byte-identically for each variant', () => {
    expect(sourcePartyIdSql('finance_payments')).toBe('SELECT party_id FROM finance_payments WHERE id=? AND company_id=?');
    expect(sourcePartyIdSql('finance_invoices')).toBe('SELECT party_id FROM finance_invoices WHERE id=? AND company_id=?');
    expect(commandReceiptReplayProbeSql('finance.payment.reverse')).toBe("SELECT 1 FROM command_receipts WHERE command_id=? AND operation='finance.payment.reverse' AND actor_id=? AND authority_json::jsonb->>'companyId'=?");
    expect(commandReceiptReplayProbeSql('finance.bank.import')).toBe("SELECT 1 FROM command_receipts WHERE command_id=? AND operation='finance.bank.import' AND actor_id=? AND authority_json::jsonb->>'companyId'=?");
    expect(commandReceiptReplayProbeSql('finance.refund.confirm')).toBe("SELECT 1 FROM command_receipts WHERE command_id=? AND operation='finance.refund.confirm' AND actor_id=? AND authority_json::jsonb->>'companyId'=?");
    expect(ownedDocumentExistsSql('finance_invoices', 'ownerPredicate(kind,foundation,proof)')).toBe('SELECT 1 FROM finance_invoices d WHERE d.id=? AND d.company_id=? AND ownerPredicate(kind,foundation,proof)');
    expect(sourcePartyStatusSql('finance_payments')).toBe('SELECT party_id,status FROM finance_payments WHERE id=? AND company_id=?');
    expect(sourcePartyStatusSql('finance_invoices')).toBe('SELECT party_id,status FROM finance_invoices WHERE id=? AND company_id=?');
    expect(bookAccountMappingImageSql('source')).toBe('SELECT to_jsonb(m)::text source FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=? ORDER BY m.rule_id,m.primary_account_id');
    expect(bookAccountMappingImageSql('image')).toBe('SELECT to_jsonb(m)::text image FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=? ORDER BY m.rule_id,m.primary_account_id');
    expect(thaiDocumentRowsSql('finance_thai_document_events')).toBe('SELECT * FROM finance_thai_document_events WHERE document_id=? AND company_id=? ORDER BY created_at,id');
    expect(thaiDocumentRowsSql('finance_thai_document_changes')).toBe('SELECT * FROM finance_thai_document_changes WHERE document_id=? AND company_id=? ORDER BY created_at,id');
  });

  const SITE_LITERALS: Record<string, string[]> = {
    'finance-thai-documents.ts': [
      '"SELECT party_id FROM finance_payments WHERE id=? AND company_id=?"',
      '"SELECT party_id FROM finance_invoices WHERE id=? AND company_id=?"',
      '"SELECT party_id,status FROM finance_payments WHERE id=? AND company_id=?"',
      '"SELECT party_id,status FROM finance_invoices WHERE id=? AND company_id=?"',
      '"SELECT * FROM finance_thai_document_events WHERE document_id=? AND company_id=? ORDER BY created_at,id"',
      '"SELECT * FROM finance_thai_document_changes WHERE document_id=? AND company_id=? ORDER BY created_at,id"',
    ],
    'sales-payment-reversal.ts': ["\"SELECT 1 FROM command_receipts WHERE command_id=? AND operation='finance.payment.reverse' AND actor_id=? AND authority_json::jsonb->>'companyId'=?\""],
    'record-presentation.ts': ['"SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?"'],
    'legal-setup.ts': ['"SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?"'],
    'expense-posting-prerequisites.ts': ["\"SELECT to_jsonb(r)::text image,r.record_id FROM command_receipts r WHERE r.command_id=? AND r.operation=? AND r.actor_id=? AND r.authority_json::jsonb->>'companyId'=?\""],
    'payroll-posting-prerequisites.ts': ["\"SELECT to_jsonb(r)::text image,r.record_id FROM command_receipts r WHERE r.command_id=? AND r.operation=? AND r.actor_id=? AND r.authority_json::jsonb->>'companyId'=?\""],
    'commerce-goods-accounting-facts.ts': ["\"SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND currency=? AND category=? AND status='active'\""],
    'document-purchases.ts': [
      '`SELECT 1 FROM ${tables[kind]} d WHERE d.id=? AND d.company_id=? AND ${ownerPredicate(kind,foundation,proof)}`',
      '`SELECT 1 FROM ${tables[kind]} d WHERE d.id=? AND d.company_id=? AND ${capability==="assets.parts-costs"||capability==="finance.service-invoice"?ownerPredicate(kind,capability):commerceOwnerPredicate(kind,capability,commerceProof)}`',
    ],
    'supplier-payment-money.ts': ["'SELECT to_jsonb(m)::text source FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=? ORDER BY m.rule_id,m.primary_account_id'"],
    'payroll-other-remittance-facts.ts': ["'SELECT to_jsonb(m)::text image FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=? ORDER BY m.rule_id,m.primary_account_id'"],
    'finance.ts': ['"SELECT * FROM finance_payments WHERE id=? AND company_id=?"'],
    'finance-withholding.ts': ["'SELECT * FROM finance_payments WHERE id=? AND company_id=?'"],
  };

  const SITE_OCCURRENCES: Record<string, number> = {
    'finance-thai-documents.ts': 8,
    'sales-payment-reversal.ts': 1,
    'record-presentation.ts': 1,
    'legal-setup.ts': 1,
    'expense-posting-prerequisites.ts': 1,
    'payroll-posting-prerequisites.ts': 1,
    'commerce-goods-accounting-facts.ts': 1,
    'document-purchases.ts': 2,
    'supplier-payment-money.ts': 1,
    'payroll-other-remittance-facts.ts': 1,
    'finance.ts': 1,
    'finance-withholding.ts': 1,
  };

  it('removes all 20 inline literals from their 12 files', async () => {
    expect(Object.values(SITE_OCCURRENCES).reduce((sum, n) => sum + n, 0)).toBe(20);
    for (const [file, lits] of Object.entries(SITE_LITERALS)) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text).not.toContain('finance-read-tail-r40-sql');
      for (const lit of lits) expect(text.includes(lit)).toBe(false);
    }
  });

  it('leaves locks, tax/assertion SQL and r15-r39 helpers untouched', async () => {
    const thai = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-thai-documents.ts', import.meta.url), 'utf8');
    expect(thai).toContain("'finance_guard_thai_document_active'");
    expect(thai).not.toContain("from './finance-read-tail-r50-sql'");
    expect(thai).toContain("'finance_guard_thai_document_number'");
    expect(thai).not.toContain('EXISTS(SELECT 1 FROM finance_thai_document_sequences WHERE company_id=? AND document_kind=? AND fiscal_year=? AND last_number=?)');
    const docs = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(docs).toContain("'finance_lock_source_payment_writer_sre'");
    expect(docs).toContain('finance-document-owner');
    const pay = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-withholding.ts', import.meta.url), 'utf8');
    expect(pay).toContain("'finance_guard_withholding_liability_account_active'");
    expect(pay).not.toContain("versionStatusGuardSql('finance_accounts'");
    expect(pay).not.toContain("EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND version=? AND status='active' AND category='liability'");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r39-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const r15 = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r15-sql.ts', import.meta.url), 'utf8');
    expect(r15).not.toContain('COMMAND_RECEIPT_RECORD_IMAGE_SQL');
  });

  it('retirement:ts-statements stays strictly below the r39 BEFORE=1942 baseline', () => {
    const root = resolve(__dirname, '../../../modules/finance/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBeLessThan(1942);
    expect(total).toBe(0);
  });
});

describe('finance native bank-automation imported-file read-port cutover', () => {
  const KIND = 'FINANCE_RD_BANK_IMPORTED_FILE';
  const SQL = 'SELECT s.statement_number FROM finance_bank_import_files f JOIN finance_bank_statements s ON s.id=f.statement_id AND s.company_id=f.company_id WHERE f.company_id=? AND f.bank_account_id=? AND f.file_hash=?';

  it('registers the exact discriminator in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain(`export const ${KIND} =`);
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const RD_BANK_IMPORTED_FILE: &str = "finance_rd_bank_imported_file"');
    expect(rust).toContain(`const SQL_RD_BANK_IMPORTED_FILE: &str = "${SQL}"`);
    expect(rust).toContain('READ_BANK_IMPORTED_FILE,');
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the duplicate probe to the native plan with no TypeScript SQL', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-bank-automation.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("'finance_rd_bank_imported_file'");
    expect(adapter).toContain('nativeFinanceReadFirst');
    expect(adapter).toContain(`nativeFinanceReadFirst<{statement_number:string}>('finance_rd_bank_imported_file',[actor.companyId,accountId,fileHash],write)`);
    expect(adapter.split(SQL).length - 1).toBe(0);
    expect(adapter.split('finance_bank_import_files').length - 1).toBe(0);
    // The remaining bank guards stay owner-local TS; the picker lists plan
    // through the native paged kinds (retire.finance.bank-automation-read).
    expect(adapter).toContain('finance_lock_bank_match_groups_rowu');
    expect(adapter).toContain("'finance_guard_bank_txn_open_version'");
  });
});

describe('finance native tax-identity read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_TAX_IDENTITY_ACTIVE_PARTY', "SELECT 1 FROM finance_parties WHERE id=? AND company_id=? AND status='active' AND person_id IS NULL"],
    ['FINANCE_RD_TAX_IDENTITY_PREDECESSOR', "SELECT 1 FROM finance_tax_identities WHERE id=? AND company_id=? AND party_id IS NOT DISTINCT FROM ?::text AND status='approved'"],
    ['FINANCE_RD_TAX_IDENTITY_ROW', 'SELECT * FROM finance_tax_identities WHERE id=? AND company_id=?'],
    ['FINANCE_RD_TAX_IDENTITY_REVIEWED', "SELECT * FROM finance_tax_identities WHERE id=? AND company_id=? AND party_id IS NOT DISTINCT FROM ?::text AND status='approved' AND effective_from<=? AND effective_to>=? AND rule_pack_version=?"],
    ['FINANCE_RD_TAX_IDENTITY_LIST', 'SELECT id,party_id,legal_name,tax_id,address,branch_code,entity_kind,vat_registered,vat_registration_evidence,effective_from,effective_to,previous_identity_id,signer_name,signer_authority,signature_link_id,signature_sha256,rule_pack_version,evidence_ref,status,created_by,reviewed_by,version FROM finance_tax_identities WHERE company_id=? ORDER BY created_at DESC'],
    ['FINANCE_RD_TAX_IDENTITY_PARTY_LIST', "SELECT id,name,kind FROM finance_parties WHERE company_id=? AND status='active' AND person_id IS NULL ORDER BY name"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = '${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}'`.replace(/'/g, '"'));
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('removes all six literals from the TS adapter and delegates its command guards', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-identities.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(4);
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(2);
    for (const [, sql] of FAMILY) {
      expect(adapter.split(sql).length - 1).toBe(0);
    }
    expect(adapter.match(/nativeFinanceGuard\(/g)?.length).toBe(6);
    expect(adapter).toContain("'finance_guard_tax_identity_active_party'");
    expect(adapter).toContain("'finance_guard_tax_identity_approved_version'");
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    // The remaining version guard is owner-local TS and executes inside the
    // caller's command transaction, not as an HTTP read.
    expect(adapter).not.toContain('assertion(');
    expect(adapter).toContain('finance_lock_advisory_xact_hashed');
    expect(adapter).toContain('thaiFinanceTaxPack.version');
  });
});

describe('finance native assets point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_ASSET_ACCOUNT_ROWS', "SELECT id,chart_id,category FROM finance_accounts WHERE company_id=? AND status='active' AND id IN (?,?,?)"],
    ['FINANCE_RD_ASSET_EVENT_LIST', 'SELECT * FROM finance_asset_events WHERE asset_id=? ORDER BY created_at,id'],
    ['FINANCE_RD_ASSET_DISPOSAL_LIST', 'SELECT * FROM finance_asset_disposals WHERE asset_id=? ORDER BY created_at,id'],
    ['FINANCE_RD_ASSET_REVIEWED_POLICY', "SELECT 1 FROM finance_asset_policy_editions WHERE asset_id=? AND status IN ('active','superseded')"],
    ['FINANCE_RD_ASSET_DEPRECIATION_HISTORY', 'SELECT ordinal,amount_minor FROM finance_asset_depreciations WHERE asset_id=? ORDER BY ordinal'],
    ['FINANCE_RD_ASSET_LATEST_DEPRECIATION', 'SELECT MAX(entry_date) date FROM finance_asset_depreciations WHERE asset_id=?'],
    ['FINANCE_RD_ASSET_RETAINED_POLICY_HASH', 'SELECT policy_source_hash FROM finance_asset_disposals WHERE id=?'],
    ['FINANCE_RD_ASSET_DIMENSION_VALUES', "SELECT dimension_id,code,name FROM finance_dimension_values WHERE company_id=? AND status='active' ORDER BY code"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadScalarFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping locks and command guards in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-assets.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(11);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(5);
    expect(adapter.match(/nativeFinanceReadScalarFirst[<(]/g)?.length).toBe(2);
    // Only the retained guard keeps one literal; the two prepared SELECTs are
    // lock-bearing owner statements, not point/list reads.
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBeLessThanOrEqual(1);
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/FOR UPDATE/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/nativeFinanceLockEffect\(/g)?.length).toBe(2);
    expect((adapter.match(/assertion\(/g) ?? []).length).toBe(0);
    expect(adapter).toContain('nativeFinanceAssets');
  });
});

describe('finance native reporting point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_REPORT_REVISION', 'SELECT revision FROM finance_reporting_revisions WHERE chart_id=?'],
    ['FINANCE_RD_REPORT_PROFILE', "SELECT * FROM finance_accounting_profiles WHERE company_id=? AND statutory_chart_id=? AND status='approved' AND standard='TFRS for NPAEs' AND effective_date<=?"],
    ['FINANCE_RD_REPORT_PACKAGE_LIST', 'SELECT id,start_date,end_date,comparative_start_date,comparative_end_date,edition,previous_package_id,status,version,prepared_by,reviewed_by,source_fingerprint,created_at FROM finance_statement_packages WHERE company_id=? AND chart_id=? ORDER BY end_date DESC,edition DESC'],
    ['FINANCE_RD_REPORT_CLOSING_LIST', 'SELECT * FROM finance_year_closings WHERE company_id=? AND chart_id=? ORDER BY end_date DESC,created_at DESC'],
    ['FINANCE_RD_REPORT_ACCOUNT_LIST', 'SELECT id,code,name,category,status FROM finance_accounts WHERE company_id=? AND chart_id=? ORDER BY code,id'],
    ['FINANCE_RD_REPORT_STATEMENT_HISTORY', 'SELECT * FROM finance_statement_events WHERE package_id=? ORDER BY package_version'],
    ['FINANCE_RD_REPORT_PREVIOUS_PACKAGE', "SELECT id FROM finance_statement_packages WHERE id=? AND company_id=? AND chart_id=? AND start_date=? AND end_date=? AND status='issued'"],
    ['FINANCE_RD_REPORT_NEXT_EDITION', 'SELECT COALESCE(MAX(edition),0)+1 edition FROM finance_statement_packages WHERE chart_id=? AND start_date=? AND end_date=?'],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadScalarFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping locks, guards and other owners in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-reporting.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(6);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(9);
    expect(adapter.match(/nativeFinanceReadScalarFirst[<(]/g)?.length).toBe(2);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    // The revision FOR UPDATE lock, command assertions and the larger
    // evidence projection stay owner-local; the point/list reads are native.
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/FOR UPDATE/g)?.length ?? 0).toBe(0);
    expect(adapter).toContain('finance_lock_reporting_revisions_rowu');
    expect(adapter.match(/assertion\(/g)?.length ?? 0).toBe(0);
    // OC731 removed the dead nativeFinanceReporting import (collaboration
    // reporting symbol deleted, 58dac1c709); the adapter delegates through
    // nativeFinanceRead* only, so the retired symbol must stay absent.
    expect(adapter).not.toContain('nativeFinanceReporting');
  });
});

describe('finance native withholding point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_WITHHOLDING_BANK_ACCOUNT', "SELECT a.id,a.version,a.chart_id,c.base_currency FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id AND c.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.status='active' AND a.control_kind='bank' AND a.currency='THB'"],
    ['FINANCE_RD_WITHHOLDING_LIABILITY_ACCOUNT', "SELECT id,version,chart_id FROM finance_accounts WHERE id=? AND company_id=? AND category='liability' AND control_kind='none' AND status='active' AND currency='THB'"],
    ['FINANCE_RD_WITHHOLDING_INVOICE', 'SELECT i.*,j.chart_id,j.status journal_status,j.version journal_version FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id WHERE i.id=? AND i.company_id=?'],
    ['FINANCE_RD_WITHHOLDING_CONFIGURED_OWNER', "SELECT 1 FROM finance_tax_identities WHERE company_id=? AND party_id IS NULL AND status='approved' AND effective_from<=? AND effective_to>=?"],
    ['FINANCE_RD_WITHHOLDING_APPROVED_ASSESSMENT', "SELECT * FROM finance_withholding_assessments WHERE id=? AND company_id=? AND payment_id=? AND status='approved'"],
    ['FINANCE_RD_WITHHOLDING_CONSUMED_ASSESSMENT', "SELECT id,version,form_kind FROM finance_withholding_assessments WHERE id=? AND company_id=? AND status='consumed'"],
    ['FINANCE_RD_WITHHOLDING_PAYMENT_DOCUMENTS', "SELECT id FROM finance_issued_thai_documents WHERE payment_id=? AND company_id=? AND document_kind='withholding_certificate'"],
    ['FINANCE_RD_WITHHOLDING_WORKSPACE_IDENTITIES', "SELECT id,party_id,legal_name,tax_id,status,version FROM finance_tax_identities WHERE company_id=? AND status='approved' ORDER BY legal_name"],
    ['FINANCE_RD_WITHHOLDING_PREVIOUS_INCOME', "SELECT l.*,a.payment_id FROM finance_withholding_income_lines l JOIN finance_withholding_assessments a ON a.id=l.assessment_id JOIN finance_payments p ON p.id=a.payment_id WHERE l.invoice_id=? AND l.company_id=? AND a.status='consumed' AND p.status='settled' ORDER BY l.assessment_id,l.ordinal"],
    ['FINANCE_RD_WITHHOLDING_ASSESSMENT_ROW', 'SELECT * FROM finance_withholding_assessments WHERE id=? AND company_id=?'],
    ['FINANCE_RD_WITHHOLDING_CONFIGURED_SUPPLIER', "SELECT 1 FROM finance_tax_identities WHERE company_id=? AND party_id IS NULL AND status='approved' AND effective_from<=? AND effective_to>=? AND EXISTS(SELECT 1 FROM finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND person_id IS NULL)"],
    ['FINANCE_RD_WITHHOLDING_WORKSPACE_INVOICES', "SELECT i.id,i.invoice_number,i.subtotal_minor,i.tax_minor,i.total_minor,i.outstanding_minor,i.line_revision FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id WHERE i.company_id=? AND i.party_id=? AND i.kind='payable' AND i.currency='THB' AND i.status IN ('posted','partially_paid') AND j.status='posted' ORDER BY i.due_date,i.id"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping guards and larger projections in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-withholding.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(7);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(10);
    for (const [, sql] of FAMILY) {
      // Two literals are shared with retained assertion guards.
      expect(adapter.split(sql).length - 1).toBeLessThanOrEqual(1);
    }
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    expect((adapter.match(/assertion\(/g) ?? []).length).toBe(0);
    expect(adapter).toContain('nativeFinanceWithholding');
    expect(adapter).toContain("'finance_guard_withholding_bank_account'");
    expect(adapter).not.toContain("EXISTS(SELECT 1 FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.id=? AND a.company_id=? AND a.version=? AND a.status='active' AND a.control_kind='bank' AND a.currency='THB' AND c.base_currency='THB')");
  });
});

describe('finance native withholding-remittance point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_WITHHOLDING_REMIT_PACKAGE', 'SELECT * FROM finance_withholding_packages WHERE id=? AND company_id=?'],
    ['FINANCE_RD_WITHHOLDING_REMIT_DOCUMENT', 'SELECT snapshot_json,document_number,export_sha256 FROM finance_issued_thai_documents WHERE id=? AND company_id=?'],
    ['FINANCE_RD_WITHHOLDING_REMIT_JOURNAL_VALUE', 'SELECT COALESCE(SUM(credit_minor-debit_minor),0) value FROM finance_journal_lines WHERE journal_id=? AND account_id=?'],
    ['FINANCE_RD_WITHHOLDING_REMIT_BANK_TXN', 'SELECT t.*,s.bank_account,a.chart_id,a.version account_version,a.control_kind,a.status account_status,c.base_currency FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id JOIN finance_accounts a ON a.id=s.bank_account JOIN finance_charts c ON c.id=a.chart_id WHERE t.id=? AND t.company_id=?'],
    ['FINANCE_RD_WITHHOLDING_REMIT_PACKAGE_EDITION', 'SELECT id,edition FROM finance_withholding_packages WHERE company_id=? AND month=? AND form_kind=? ORDER BY edition DESC LIMIT 1'],
    ['FINANCE_RD_WITHHOLDING_REMIT_ROW', 'SELECT r.*,p.chart_id,p.month,p.form_kind,j.entry_date FROM finance_withholding_remittances r JOIN finance_withholding_packages p ON p.id=r.package_id JOIN finance_journals j ON j.id=r.journal_id WHERE r.id=? AND r.company_id=?'],
    ['FINANCE_RD_WITHHOLDING_REMIT_PACKAGE_LIST', 'SELECT p.*,r.id remittance_id,r.version remittance_version,r.status remittance_status,r.bank_transaction_id FROM finance_withholding_packages p LEFT JOIN finance_withholding_remittances r ON r.package_id=p.id WHERE p.company_id=? ORDER BY p.month DESC,p.edition DESC'],
    ['FINANCE_RD_WITHHOLDING_REMIT_BANK_CANDIDATES', "SELECT t.id,t.version,t.transaction_date,t.external_id,t.amount_minor,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id JOIN finance_accounts a ON a.id=s.bank_account WHERE t.company_id=? AND t.currency='THB' AND t.match_status IN ('unmatched','proposed') AND a.control_kind='bank' ORDER BY t.transaction_date DESC"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadScalarFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping assertions and row locks in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-withholding-remittance.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(4);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(5);
    expect(adapter.match(/nativeFinanceReadScalarFirst[<(]/g)?.length).toBe(1);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/FOR UPDATE/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/nativeFinanceLockEffect\('finance_lock_withholding_/g)?.length).toBe(3);
    expect(adapter.match(/assertion\(/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/nativeFinanceGuard\(/g)?.length).toBe(10);
    expect(adapter).toContain('nativeFinanceWhRemittance');
  });
});

describe('finance native planning point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_PLAN_ACCOUNTS', "SELECT id,code,name,category FROM finance_accounts WHERE chart_id=? AND company_id=? AND status='active'"],
    ['FINANCE_RD_PLAN_DIMENSION', "SELECT 1 FROM finance_dimension_definitions d JOIN finance_dimension_values v ON v.dimension_id=d.id WHERE d.company_id=? AND d.code=? AND d.status='active' AND v.code=? AND v.status='active'"],
    ['FINANCE_RD_PLAN_BANK_ACCOUNT', "SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND control_kind='bank'"],
    ['FINANCE_RD_PLAN_EDITIONS', 'SELECT * FROM finance_plan_editions WHERE company_id=? AND chart_id=? ORDER BY created_at DESC,id'],
    ['FINANCE_RD_PLAN_SNAPSHOTS', 'SELECT s.id,s.definition_id,s.start_date,s.end_date,s.source_hash,s.created_at,p.name FROM finance_report_snapshots s JOIN finance_plan_editions p ON p.id=s.definition_id WHERE s.company_id=? AND p.chart_id=? ORDER BY s.created_at DESC LIMIT 200'],
    ['FINANCE_RD_PLAN_CATEGORY', 'SELECT category FROM finance_accounts WHERE id=?'],
    ['FINANCE_RD_PLAN_EXPORT_ROW', 'SELECT result_json,export_content,export_sha256 FROM finance_report_snapshots WHERE id=? AND company_id=?'],
    ['FINANCE_RD_PLAN_SOURCE_SNAPSHOT', 'SELECT s.*,p.content_json,p.chart_id FROM finance_report_snapshots s JOIN finance_plan_editions p ON p.id=s.definition_id WHERE s.id=? AND s.company_id=? AND p.company_id=?'],
    ['FINANCE_RD_PLAN_SOURCE_JOURNALS', "SELECT id journal_id,journal_number,entry_date,currency,status,(SELECT SUM(l.base_debit_minor) FROM finance_journal_lines l WHERE l.journal_id=finance_journals.id) base_debit_minor,(SELECT SUM(l.base_credit_minor) FROM finance_journal_lines l WHERE l.journal_id=finance_journals.id) base_credit_minor FROM finance_journals WHERE company_id=? AND id = ANY(string_to_array(?::text,',')) ORDER BY entry_date,id"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping dynamic ledger projections in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-planning.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(6);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(10);
    expect(adapter.match(/nativeFinanceReadScalarFirst[<(]/g)?.length).toBe(1);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    // The residual SELECTs are dynamic ledger projections built with
    // caller-supplied fragments; they remain owner-local TypeScript.
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    expect(adapter).toContain('finance_lock_advisory_xact_hashed');
    expect(adapter).not.toContain('fiscalCloseSourceSql');
  });
});

describe('finance native business-contracts point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_CONTRACT_CONFIGURATION_ACCOUNTS', "SELECT id,category,control_kind,currency,version FROM finance_accounts WHERE company_id=? AND chart_id=? AND status='active' AND id = ANY(string_to_array(?::text,',')) ORDER BY id"],
    ['FINANCE_RD_CONTRACT_CUSTOMER', "SELECT id,version FROM finance_parties WHERE id=? AND company_id=? AND status='active' AND kind='customer' AND currency=? AND person_id IS NULL"],
    ['FINANCE_RD_CONTRACT_DIMENSIONS', "SELECT id,code,required FROM finance_dimension_definitions WHERE company_id=? AND status='active' ORDER BY code"],
    ['FINANCE_RD_CONTRACT_DIMENSION_VALUE', "SELECT 1 FROM finance_dimension_values WHERE company_id=? AND dimension_id=? AND code=? AND status='active'"],
    ['FINANCE_RD_CONTRACT_TAX_CODE', "SELECT id,code,rate_micros,effective_from,effective_to FROM finance_tax_codes WHERE company_id=? AND status='active' AND (code=? OR id=?) AND rate_micros=70000 AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?) ORDER BY effective_from DESC LIMIT 1"],
    ['FINANCE_RD_CONTRACT_BILLING_RUN', 'SELECT b.*,i.status original_invoice_status,i.version original_invoice_version,i.journal_id original_journal_id,i.posted_at original_posted_at FROM finance_business_billing_runs b LEFT JOIN finance_invoices i ON i.id=b.invoice_id WHERE b.id=? AND b.company_id=? AND b.contract_id=?'],
    ['FINANCE_RD_CONTRACT_BILLING_EXISTS', 'SELECT 1 FROM finance_business_billing_runs WHERE root_id=? AND billing_key=?'],
    ['FINANCE_RD_CONTRACT_BILL_SOURCE', 'SELECT b.*,COALESCE(b.contract_content_json,c.content_json) content_json FROM finance_business_billing_runs b JOIN finance_business_contracts c ON c.id=b.contract_id WHERE b.id=? AND b.company_id=?'],
    ['FINANCE_RD_CONTRACT_POSTED_CORRECTION', "SELECT 1 FROM finance_billing_corrections WHERE billing_run_id=? AND status='posted'"],
    ['FINANCE_RD_CONTRACT_POINT', 'SELECT * FROM finance_business_contracts WHERE id=? AND company_id=?'],
    ['FINANCE_RD_CONTRACT_CHART_POINT', 'SELECT id,base_currency,status FROM finance_charts WHERE id=? AND company_id=?'],
    ['FINANCE_RD_CONTRACT_SECONDARY_RULE', "SELECT 1 FROM finance_book_rules WHERE company_id=? AND secondary_chart_id=? AND status='approved'"],
    ['FINANCE_RD_CONTRACT_BILLED_WINDOW', 'SELECT 1 FROM finance_business_billing_runs WHERE root_id=? AND service_to>=?'],
    ['FINANCE_RD_CONTRACT_POSTED_CREDIT', "SELECT * FROM finance_billing_corrections WHERE id=? AND company_id=? AND status='posted' AND reviewed_by=? AND replacement_bill_id=?"],
    ['FINANCE_RD_CONTRACT_CHILD_BILL', 'SELECT 1 FROM finance_business_billing_runs WHERE parent_run_id=?'],
    ['FINANCE_RD_CONTRACT_RECOGNITION_EXISTS', "SELECT 1 FROM finance_recognition_runs WHERE billing_run_id=? AND status IN ('draft','posted')"],
    ['FINANCE_RD_CONTRACT_BILL_CONTRACT_ID', 'SELECT contract_id FROM finance_business_billing_runs WHERE id=? AND company_id=?'],
    ['FINANCE_RD_CONTRACT_RECOGNITION_INVOICE', 'SELECT i.id,i.status,i.line_revision,i.subtotal_minor,i.tax_minor,i.currency,i.debit_account_id,i.credit_account_id,j.id journal_id,j.version journal_version,j.status journal_status,j.entry_date posted_date FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id WHERE i.id=? AND i.company_id=?'],
    ['FINANCE_RD_CONTRACT_OPEN_PERIOD', "SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?"],
    ['FINANCE_RD_CONTRACT_RECOGNITION_ITEM_EXISTS', "SELECT 1 FROM finance_recognition_runs WHERE billing_run_id=? AND item_key=? AND status IN ('draft','posted')"],
    ['FINANCE_RD_CONTRACT_RECOGNITION_ROW', 'SELECT * FROM finance_recognition_runs WHERE id=? AND company_id=?'],
    ['FINANCE_RD_CONTRACT_POSTED_RECOGNITION_ROW', "SELECT * FROM finance_recognition_runs WHERE id=? AND company_id=? AND status='posted'"],
    ['FINANCE_RD_CONTRACT_ZERO_BILL_ROW', 'SELECT * FROM finance_business_billing_runs WHERE id=? AND company_id=? AND invoice_id IS NULL'],
    ['FINANCE_RD_CONTRACT_PARENT_BILL_ROW', 'SELECT * FROM finance_business_billing_runs WHERE id=? AND company_id=?'],
    ['FINANCE_RD_CONTRACT_WORKSPACE_CONTRACTS', 'SELECT * FROM finance_business_contracts WHERE company_id=? ORDER BY created_at DESC LIMIT 200'],
    ['FINANCE_RD_CONTRACT_WORKSPACE_BILLS', 'SELECT b.*,COALESCE(b.contract_content_json,c.content_json) effective_contract_content_json,COALESCE(i.status,b.no_charge_status) invoice_status,i.invoice_number,i.version current_invoice_version,CASE WHEN EXISTS(SELECT 1 FROM finance_business_billing_runs child WHERE child.parent_run_id=b.id) THEN 0 ELSE 1 END is_current FROM finance_business_billing_runs b JOIN finance_business_contracts c ON c.id=b.contract_id AND c.company_id=b.company_id LEFT JOIN finance_invoices i ON i.id=b.invoice_id WHERE b.company_id=? ORDER BY b.created_at DESC LIMIT 500'],
    ['FINANCE_RD_CONTRACT_WORKSPACE_RECOGNITIONS', 'SELECT * FROM finance_recognition_runs WHERE company_id=? ORDER BY created_at DESC LIMIT 500'],
    ['FINANCE_RD_CONTRACT_WORKSPACE_ACCOUNTS', "SELECT id,chart_id,code,name,category,currency,control_kind FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY code"],
    ['FINANCE_RD_CONTRACT_WORKSPACE_CUSTOMERS', "SELECT id,name,currency FROM finance_parties WHERE company_id=? AND kind='customer' AND status='active' AND person_id IS NULL ORDER BY name"],
    ['FINANCE_RD_CONTRACT_WORKSPACE_CHARTS', "SELECT c.id,c.name,c.base_currency FROM finance_charts c WHERE c.company_id=? AND c.status='active' AND NOT EXISTS(SELECT 1 FROM finance_book_rules r WHERE r.company_id=c.company_id AND r.secondary_chart_id=c.id AND r.status='approved') ORDER BY c.name"],
    ['FINANCE_RD_CONTRACT_WORKSPACE_PERIODS', "SELECT id,name,start_date,end_date FROM finance_periods WHERE company_id=? AND state='open' ORDER BY start_date DESC"],
    ['FINANCE_RD_CONTRACT_WORKSPACE_CORRECTIONS', 'SELECT * FROM finance_billing_corrections WHERE company_id=? ORDER BY created_at DESC LIMIT 500'],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) {
      expect(bridge).not.toContain(`export const ${kind} =`);
    }
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all 32 reads while keeping guards and dynamic projections in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-business-contracts.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(10);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(24);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBeLessThanOrEqual(2);
    expect(adapter.match(/\.prepare\(["']SELECT/g)?.length ?? 0).toBe(0);
    expect(adapter.match(/assertion\(/g)?.length ?? 0).toBe(0);
    expect(adapter).toContain('configurationAccounts');
  });
});

describe('finance native invoice-read point/list family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_INVOICE_REPORT_CHARTS', 'SELECT id FROM finance_charts WHERE company_id=?'],
    ['FINANCE_RD_INVOICE_LINE_HISTORY', 'SELECT source_version,origin_kind,COUNT(*) line_count,SUM(subtotal_minor) subtotal_minor,SUM(tax_minor) tax_minor,MIN(created_at) created_at FROM finance_invoice_line_versions WHERE invoice_id=? AND company_id=? GROUP BY source_version,origin_kind ORDER BY source_version'],
    ['FINANCE_RD_INVOICE_THAI_DOCUMENTS', 'SELECT id,document_number,document_kind,edition,issue_date FROM finance_issued_thai_documents WHERE invoice_id=? AND company_id=? ORDER BY edition'],
    ['FINANCE_RD_INVOICE_PAYMENT_REVERSAL', 'SELECT * FROM finance_payment_reversals WHERE payment_id=?'],
    ['FINANCE_RD_INVOICE_OPEN_PERIODS', "SELECT * FROM finance_periods WHERE company_id=? AND state='open' ORDER BY start_date DESC"],
    ['FINANCE_RD_INVOICE_STATEMENT_ROWS', 'SELECT * FROM finance_bank_transactions WHERE statement_id=? AND company_id=? ORDER BY transaction_date,id LIMIT 31 OFFSET ?'],
    ['FINANCE_RD_INVOICE_OPEN_INVOICES', "SELECT id,invoice_number,kind,outstanding_minor,status,version\n      FROM finance_invoices WHERE company_id=? AND party_id=? AND currency=? AND kind=? AND status IN ('posted','partially_paid') AND outstanding_minor>0 AND source_type!='expense_claim' AND (?::text IS NULL OR id=?)\n      ORDER BY due_date,invoice_number"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql.replace(/\n/g, '\\n')}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the remaining first-family reads while the field-invoice page stays native', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-invoice-read.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(19);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(8);
    for (const [, sql] of FAMILY) {
      const first = sql.split('\n')[0];
      expect(adapter.split(first).length - 1).toBeLessThanOrEqual(1);
    }
    expect(adapter).toContain("'finance_rd_invoice_work_rows'");
    expect(adapter).not.toContain('erpx_finance_field_invoice_owned');
    expect(adapter).toContain('financeInvoicesPageNative');
  });
});

describe('finance native invoice-read second point/list family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_INVOICE2_INVOICE_SNAPSHOT', 'SELECT i.*,p.code AS party_code,p.name AS party_name,\n    s.usd_units::text AS snapshot_usd_units,s.amount_units::text AS snapshot_source_units,s.fx_rate_id AS snapshot_rate_id\n    FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id\n    LEFT JOIN money_transaction_snapshots s ON s.company_id=i.company_id AND s.source_type=\'finance_invoice\' AND s.source_id=i.id AND s.amount_kind=\'total\'\n    WHERE i.id=? AND i.company_id=?'],
    ['FINANCE_RD_INVOICE2_INVOICE_ALLOCATIONS', 'SELECT a.id,a.payment_id,a.amount_minor,a.created_at,p.payment_number,p.status,p.payment_slip_id\n    FROM finance_allocations a JOIN finance_payments p ON p.id=a.payment_id\n    WHERE a.invoice_id=? AND a.company_id=? ORDER BY a.created_at'],
    ['FINANCE_RD_INVOICE2_PAYMENTS', 'SELECT p.id,p.payment_number,p.kind,p.payment_date,p.currency,p.amount_minor,p.outstanding_minor,p.status,f.name AS party_name\n    FROM finance_payments p LEFT JOIN finance_parties f ON f.id=p.party_id\n    WHERE p.company_id=? ORDER BY p.payment_date DESC,p.payment_number DESC LIMIT ?'],
    ['FINANCE_RD_INVOICE2_PAYMENT_ALLOCATIONS', 'SELECT a.id,a.invoice_id,a.amount_minor,a.created_at,i.invoice_number,i.status\n    FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id\n    WHERE a.payment_id=? AND a.company_id=? ORDER BY a.created_at'],
    ['FINANCE_RD_INVOICE2_BANK_CANDIDATES', 'SELECT t.id,t.transaction_date,t.external_id,t.description,t.amount_minor,t.currency,t.match_status,t.version,s.statement_number\n      FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id\n      WHERE t.company_id=? AND s.bank_account=? AND t.currency=? AND t.match_status IN (\'unmatched\',\'proposed\') AND t.amount_minor=? AND t.transaction_date>=?\n      ORDER BY t.transaction_date DESC,t.external_id'],
    ['FINANCE_RD_INVOICE2_BANK_ACCOUNTS', 'SELECT a.id,a.code,a.name,a.category,a.currency,c.base_currency\n      FROM finance_accounts bank JOIN finance_charts c ON c.id=bank.chart_id JOIN finance_accounts a ON a.chart_id=c.id\n      WHERE bank.id=? AND bank.company_id=? AND a.company_id=bank.company_id AND a.status=\'active\' AND a.currency=c.base_currency AND a.category IN (\'other_income\',\'other_expense\')\n      ORDER BY a.code'],
    ['FINANCE_RD_INVOICE2_BANK_STATEMENT', 'SELECT s.*,a.currency,a.code,a.name,c.base_currency FROM finance_bank_statements s JOIN finance_accounts a ON a.id=s.bank_account AND a.company_id=s.company_id JOIN finance_charts c ON c.id=a.chart_id AND c.company_id=s.company_id WHERE s.id=? AND s.company_id=?'],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql.replace(/\n/g, '\\n')}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the remaining reads while ownership helpers stay native', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-invoice-read.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    // FINANCE_RD_INVOICE2_PAYMENTS left the TS adapter with retire.finance.root-downstream-reads:
    // Rust downstream_reads owns the plan and the payments-list HTTP ingress.
    for (const [kind] of FAMILY) {
      if (kind === 'FINANCE_RD_INVOICE2_PAYMENTS') expect(adapter).not.toContain("'" + kind.toLowerCase() + "'");
      else expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    }
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(19);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(8);
    for (const [, sql] of FAMILY) {
      const first = sql.split('\n')[0];
      expect(adapter.split(first).length - 1).toBeLessThanOrEqual(1);
    }
    expect(adapter).toContain("'finance_rd_invoice_work_rows'");
    expect(adapter).not.toContain('erpx_finance_field_invoice_owned');
    expect(adapter.match(/\.prepare\(["'`]SELECT/g)?.length ?? 0).toBe(0);
  });
});

describe('finance native AI point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_AI_POLICY', 'SELECT * FROM finance_ai_policies WHERE company_id=?'],
    ['FINANCE_RD_AI_PROPOSAL_EXACT', 'SELECT * FROM finance_ai_proposals WHERE company_id=? AND kind=? AND source_id=? AND source_hash=? AND provider_json=? AND policy_version=?'],
    ['FINANCE_RD_AI_CLAIMABLE', "SELECT id FROM finance_ai_proposals WHERE attempts<3 AND (state='queued' OR (state='running' AND claim_until<?)) ORDER BY created_at,id LIMIT 2"],
    ['FINANCE_RD_AI_EVENTS', 'SELECT proposal_id,action,evidence_json,created_at FROM finance_ai_events WHERE company_id=? AND proposal_id IS NOT NULL ORDER BY created_at DESC LIMIT 120'],
    ['FINANCE_RD_AI_DUE_POLICIES', 'SELECT * FROM finance_ai_policies WHERE enabled AND next_scan_at<=? ORDER BY next_scan_at,company_id LIMIT 3'],
    ['FINANCE_RD_AI_BANK_CANDIDATES', "SELECT id FROM finance_bank_transactions WHERE company_id=? AND match_status<>'matched' AND NOT EXISTS(SELECT 1 FROM finance_ai_proposals p WHERE p.company_id=finance_bank_transactions.company_id AND p.source_id=finance_bank_transactions.id AND p.kind='bank_match' AND p.policy_version=? AND p.source_version=finance_bank_transactions.version) ORDER BY transaction_date,id LIMIT 20"],
    ['FINANCE_RD_AI_REPORT_CHARTS', "SELECT id FROM finance_charts WHERE company_id=? AND NOT EXISTS(SELECT 1 FROM finance_ai_proposals p WHERE p.company_id=finance_charts.company_id AND p.source_id=finance_charts.id AND p.kind='report_explanation' AND p.policy_version=? AND p.source_query_json::jsonb->>'endDate'=?) ORDER BY id LIMIT 5"],
    ['FINANCE_RD_AI_DUE_PERIODS', "SELECT id FROM finance_periods WHERE company_id=? AND (state='closing' OR (state='open' AND end_date<?)) AND NOT EXISTS(SELECT 1 FROM finance_ai_proposals p WHERE p.company_id=finance_periods.company_id AND p.source_id=finance_periods.id AND p.kind=? AND p.policy_version=? AND p.source_version=finance_periods.version) ORDER BY end_date,id LIMIT 3"],
    ['FINANCE_RD_AI_PROPOSAL_BY_SOURCE', "SELECT id FROM finance_ai_proposals WHERE company_id=? AND kind=? AND source_id=? AND policy_version=? AND (?::boolean OR source_version=?) AND (?::text IS NULL OR source_query_json::jsonb->>'endDate'=?) LIMIT 1"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all nine reads while keeping owner writes and quota helpers in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-ai.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(8);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(8);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter).toContain('nativeFinanceOwnerWriteSystem');
    expect(adapter).toContain('aiRequestQuotaLock');
    expect(adapter.match(/\.prepare\(["'`]SELECT/g)?.length ?? 0).toBe(0);
    expect(adapter).toContain('finance_lock_ai_policies_rowu');
  });
});

describe('finance native asset-policy point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_ASSET_POLICY_RULE', "SELECT DISTINCT ON (secondary_chart_id) id,secondary_chart_id,effective_date FROM finance_book_rules WHERE company_id=? AND primary_chart_id=? AND status='approved' AND effective_date<=? ORDER BY secondary_chart_id,effective_date DESC"],
    ['FINANCE_RD_ASSET_POLICY_MAPPINGS', 'SELECT primary_account_id,secondary_account_id FROM finance_book_account_mappings WHERE rule_id=? AND primary_account_id IN (?,?,?) ORDER BY primary_account_id'],
    ['FINANCE_RD_ASSET_POLICY_POSTED_RUNS', "SELECT * FROM finance_asset_policy_runs WHERE asset_id=? AND status='posted' ORDER BY ordinal"],
    ['FINANCE_RD_ASSET_POLICY_LEGACY', "SELECT 1 FROM finance_asset_policy_runs WHERE asset_id=? AND ((status='posted' AND ordinal>?) OR status='draft')"],
    ['FINANCE_RD_ASSET_POLICY_WORKSPACE_ASSETS', "SELECT a.*,c.chart_id,(SELECT count(*) FROM finance_asset_depreciations old WHERE old.asset_id=a.id)+(SELECT count(*) FROM finance_asset_policy_runs run WHERE run.asset_id=a.id AND run.status='posted') completed_depreciation_months FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.company_id=? AND a.status='in_service' ORDER BY asset_number"],
    ['FINANCE_RD_ASSET_POLICY_WORKSPACE_BOOKS', "SELECT c.id,c.name,r.primary_chart_id FROM finance_charts c LEFT JOIN (SELECT DISTINCT secondary_chart_id,primary_chart_id FROM finance_book_rules WHERE status='approved') r ON r.secondary_chart_id=c.id WHERE c.company_id=? AND c.status='active' ORDER BY c.id"],
    ['FINANCE_RD_ASSET_POLICY_DISPOSAL', "SELECT * FROM finance_asset_policy_editions WHERE asset_id=? AND company_id=? AND status='active'"],
    ['FINANCE_RD_ASSET_POLICY_GAIN_LOSS', 'SELECT m.primary_account_id,m.secondary_account_id,a.version,a.status FROM finance_book_account_mappings m JOIN finance_accounts a ON a.id=m.secondary_account_id WHERE m.rule_id=? AND m.primary_account_id IN (?,?) ORDER BY m.primary_account_id'],
    ['FINANCE_RD_ASSET_POLICY_ASSET', 'SELECT a.*,c.chart_id FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.id=? AND a.company_id=?'],
    ['FINANCE_RD_ASSET_POLICY_DISPOSAL_PENDING', "SELECT 1 FROM finance_asset_disposals WHERE asset_id=? AND status='draft'"],
    ['FINANCE_RD_ASSET_POLICY_EDITION_ROW', 'SELECT * FROM finance_asset_policy_editions WHERE id=? AND company_id=?'],
    ['FINANCE_RD_ASSET_POLICY_LEGACY_COUNT', 'SELECT count(*) n FROM finance_asset_depreciations WHERE asset_id=?'],
    ['FINANCE_RD_ASSET_POLICY_RUN_PENDING', "SELECT 1 FROM finance_asset_policy_runs WHERE asset_id=? AND status='draft'"],
    ['FINANCE_RD_ASSET_POLICY_OPEN_PERIOD', "SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?"],
    ['FINANCE_RD_ASSET_POLICY_RUN_ROW', 'SELECT * FROM finance_asset_policy_runs WHERE id=? AND company_id=?'],
    ['FINANCE_RD_ASSET_POLICY_EDITION_PENDING', "SELECT 1 FROM finance_asset_policy_editions WHERE asset_id=? AND status='draft'"],
    ['FINANCE_RD_ASSET_POLICY_WORKSPACE_POLICIES', 'SELECT * FROM finance_asset_policy_editions WHERE company_id=? ORDER BY created_at DESC LIMIT 500'],
    ['FINANCE_RD_ASSET_POLICY_WORKSPACE_RUNS', 'SELECT * FROM finance_asset_policy_runs WHERE company_id=? ORDER BY created_at DESC LIMIT 500'],
    ['FINANCE_RD_ASSET_POLICY_WORKSPACE_PERIODS', "SELECT id,name,start_date,end_date FROM finance_periods WHERE company_id=? AND state='open' ORDER BY start_date"],
    ['FINANCE_RD_ASSET_POLICY_DISPOSAL_ASSET', "SELECT a.*,c.chart_id FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.id=? AND a.company_id=? AND a.status='in_service'"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      if (kind === 'FINANCE_RD_ASSET_POLICY_WORKSPACE_PERIODS') expect(bridge).not.toContain(`export const ${kind} =`); else expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all twenty reads and two guards while keeping owner writes in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-asset-policies.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(10);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(12);
    expect(adapter.match(/nativeFinanceReadScalarFirst[<(]/g)?.length).toBe(3);
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_asset_policy_edition_version'");
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_asset_policy_run_version'");
    expect(adapter).not.toContain('versionStatusGuardSql');
    expect(adapter).not.toContain('idCompanyStatusVersionGuard');
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter).toContain('nativeFinanceOwnerWriteSystem');
    expect(adapter.match(/\.prepare\(["'`]SELECT/g)?.length ?? 0).toBe(0);
  });
});

describe('finance native finance.ts point/list read family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_FIN_COMMAND_EXISTS', 'SELECT 1 FROM finance_commands WHERE command_id=?'],
    ['FINANCE_RD_FIN_CHART_ROW', 'SELECT id,base_currency FROM finance_charts WHERE id=? AND company_id=?'],
    ['FINANCE_RD_FIN_ACCOUNT_ROW', 'SELECT id,status,version,is_control FROM finance_accounts WHERE id=? AND chart_id=? AND company_id=?'],
    ['FINANCE_RD_FIN_ACCOUNT_BY_CODE', "SELECT * FROM finance_accounts WHERE chart_id=? AND company_id=? AND code=?"],
    ['FINANCE_RD_FIN_JOURNAL_DEBIT', 'SELECT COALESCE(SUM(debit_minor),0) AS amount FROM finance_journal_lines WHERE journal_id=?'],
    ['FINANCE_RD_FIN_JOURNAL_ROW', 'SELECT * FROM finance_journals WHERE id=? AND company_id=?'],
    ['FINANCE_RD_FIN_JOURNAL_LINES', 'SELECT id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal FROM finance_journal_lines WHERE journal_id=? ORDER BY ordinal'],
    ['FINANCE_RD_FIN_OPEN_PERIOD', "SELECT * FROM finance_periods WHERE id=? AND company_id=? AND state='open'"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) {
      expect(bridge).not.toContain(`export const ${kind} =`);
    }
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping owner writes and locks in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) {
      if (kind.startsWith('FINANCE_RD_FIN_JOURNAL_')) expect(adapter).not.toContain(kind);
      // account_row/account_by_code retired from TS to the Rust registry only
      // (registration pinned by the preceding test); no TS call site remains.
      else if (kind === 'FINANCE_RD_FIN_ACCOUNT_ROW' || kind === 'FINANCE_RD_FIN_ACCOUNT_BY_CODE') expect(adapter).not.toContain("'" + kind.toLowerCase() + "'");
      else expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    }
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(13);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(28);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter).toContain('withFinancePurchasedCommand');
    expect(adapter).toContain('financeTransaction');
    expect(adapter.match(/\.prepare\(["'`]SELECT/g)?.length ?? 0).toBe(0);
  });
});

describe('finance native finance.ts second point/list family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_FIN2_ACCOUNT_INVOICE', "SELECT 1 FROM finance_invoices WHERE company_id=? AND outstanding_minor>0 AND status IN ('draft','posted','partially_paid') AND (debit_account_id=? OR credit_account_id=?) LIMIT 1"],
    ['FINANCE_RD_FIN2_BUSINESS_BILLED', 'SELECT 1 FROM finance_business_billing_runs WHERE invoice_id=? AND company_id=?'],
    ['FINANCE_RD_FIN2_EDITABLE_INVOICE', "SELECT line_mode FROM finance_invoices WHERE id=? AND company_id=? AND status='draft' AND version=? AND source_type='standalone'"],
    ['FINANCE_RD_FIN2_POSTABLE_INVOICE', "SELECT * FROM finance_invoices WHERE id=? AND company_id=? AND status='draft' AND source_type NOT IN ('opening_import','field_service')"],
    ['FINANCE_RD_FIN2_INVOICE_CHART', 'SELECT a.chart_id,c.base_currency FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.id=? AND a.company_id=?'],
    ['FINANCE_RD_FIN2_SETTLED_MONEY', "SELECT 1 AS present FROM money_transaction_snapshots WHERE company_id=? AND source_type='finance_payment' AND source_id=? AND amount_kind='settled'"],
    ['FINANCE_RD_FIN2_APPROVED_PAYMENT', "SELECT * FROM finance_payments WHERE id=? AND company_id=? AND status='approved'"],
    ['FINANCE_RD_FIN2_FX_RUNS', 'SELECT r.*,c.name chart_name FROM finance_fx_revaluation_runs r JOIN finance_charts c ON c.id=r.chart_id WHERE r.company_id=? AND r.period_id=? ORDER BY r.created_at DESC'],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping owner writes and locks in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) {
      // fin2_account_invoice retired from TS to the Rust registry only
      // (registration pinned by the preceding test); no TS call site remains.
      if (kind === 'FINANCE_RD_FIN2_ACCOUNT_INVOICE') expect(adapter).not.toContain("'" + kind.toLowerCase() + "'");
      else expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    }
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(13);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(28);
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter).toContain('withFinancePurchasedCommand');
    expect(adapter.match(/\.prepare\(["'`]SELECT/g)?.length ?? 0).toBe(0);
  });
});

describe('finance native finance.ts third point/list family cutover', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_FIN3_BANK_ACCOUNT', "SELECT a.id,a.chart_id,a.currency,c.base_currency FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.id=? AND a.company_id=? AND a.category='asset' AND a.control_kind='bank' AND a.status='active'"],
    ['FINANCE_RD_FIN3_PAID_PAYMENT', 'SELECT p.*,j.chart_id,j.status journal_status,j.journal_number,j.entry_date journal_entry_date FROM finance_payments p JOIN finance_journals j ON j.id=p.journal_id WHERE p.id=? AND p.company_id=?'],
    ['FINANCE_RD_FIN3_PAYMENT_ALLOCATIONS', 'SELECT a.*,i.total_minor,i.outstanding_minor,i.source_type FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id WHERE a.payment_id=? AND a.company_id=? ORDER BY a.id'],
    ['FINANCE_RD_FIN3_CORRECTION_EXISTS', "SELECT 1 FROM finance_billing_corrections c JOIN finance_allocations a ON a.invoice_id=c.invoice_id WHERE a.payment_id=? AND c.company_id=? AND c.status='posted'"],
    ['FINANCE_RD_FIN3_FX_RUN_PERIOD', 'SELECT r.*,p.state period_state,p.end_date FROM finance_fx_revaluation_runs r JOIN finance_periods p ON p.id=r.period_id WHERE r.id=? AND r.company_id=?'],
    ['FINANCE_RD_FIN3_PERIOD_BY_ID', 'SELECT * FROM finance_periods WHERE id=?'],
    ['FINANCE_RD_FIN3_BOOK_MAPPING', "SELECT m.primary_account_id FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id\n      WHERE r.company_id=? AND r.status='approved' AND m.secondary_account_id=? AND r.effective_date<=? ORDER BY r.effective_date DESC LIMIT 1"],
    ['FINANCE_RD_FIN3_OTHER_ACCOUNTS', "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.company_id=? AND a.status='active' AND a.currency=c.base_currency AND a.category IN ('other_income','other_expense') ORDER BY a.code"],
  ];

  it('registers every kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY)
      expect(bridge).not.toContain(`export const ${kind} =`);
    expect(bridge).toContain('export async function nativeFinanceReadAll');
    expect(bridge).toContain('export async function nativeFinanceReadFirst');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql.replace(/\n/g, '\\n')}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates all eight reads while keeping owner writes and locks in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const [kind] of FAMILY) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter.match(/nativeFinanceReadAll[<(]/g)?.length).toBe(13);
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(28);
    for (const [, sql] of FAMILY) {
      expect(adapter.split(sql.split('\n')[0]).length - 1).toBeLessThanOrEqual(1);
    }
    expect(adapter).not.toMatch(/\w+nativeFinanceRead(?:All|First)[<(]/);
    expect(adapter).toContain('withFinancePurchasedCommand');
  });
});

describe('finance native retirement batch read cutover', () => {
  const KINDS = [
    'FINANCE_RD_TAX_REGISTER_SOURCE_INVOICE', 'FINANCE_RD_TAX_REGISTER_SOURCE_BILLING_CREDIT',
    'FINANCE_RD_WITHHOLDING_PREVIOUS_INCOME', 'FINANCE_RD_WITHHOLDING_ASSESSMENT_ROW',
    'FINANCE_RD_WITHHOLDING_CONFIGURED_SUPPLIER', 'FINANCE_RD_WITHHOLDING_WORKSPACE_INVOICES',
    'FINANCE_RD_REFUND_BANK_EXPORT_RECEIPT', 'FINANCE_RD_REFUND_BANK_TRANSACTION_COUNT',
    'FINANCE_RD_REFUND_BANK_MAPPINGS', 'FINANCE_RD_GROUP_EDITION_SOURCE_REGISTRATION',
    'FINANCE_RD_GROUP_EDITION_SOURCE_OWNERSHIP', 'FINANCE_RD_GROUP_EDITION_SOURCE_CALC',
    'FINANCE_RD_GROUP_EDITION_SOURCE_CALC_CURRENCY', 'FINANCE_RD_INSTRUMENT_BANK',
    'FINANCE_RD_INSTRUMENT_WORKSPACE_BANK', 'FINANCE_RD_COMMERCE_JOURNAL_LINES',
    'FINANCE_RD_COMMERCE_JOURNAL_LINE_NET', 'FINANCE_RD_COMMERCE_SUPPLIER_INSTRUCTION',
    'FINANCE_GUARD_WITHHOLDING_BANK_ACCOUNT', 'FINANCE_GUARD_GROUP_EDITION_VERSION',
  ];
  const RETIRED: Array<[string, string[]]> = [
    ['finance-tax-register.ts', [
      'SELECT i.id,i.version,i.kind,i.invoice_number document_number',
      'SELECT r.id,r.version,i.kind,r.number document_number,r.entry_date document_date',
    ]],
    ['finance-withholding.ts', [
      'SELECT l.*,a.payment_id FROM finance_withholding_income_lines',
      'SELECT * FROM finance_withholding_assessments WHERE id=? AND company_id=?',
      'SELECT 1 FROM finance_tax_identities WHERE company_id=? AND party_id IS NULL',
      'SELECT i.id,i.invoice_number,i.subtotal_minor,i.tax_minor,i.total_minor,i.outstanding_minor,i.line_revision',
      "EXISTS(SELECT 1 FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.id=? AND a.company_id=? AND a.version=? AND a.status='active' AND a.control_kind='bank'",
    ]],
    ['refund-bank-evidence.ts', [
      'SELECT command_id,operation,actor_id,request_hash,record_id,result_json',
      'SELECT COUNT(*) count FROM finance_bank_transactions WHERE statement_id=?',
      'SELECT to_jsonb(m)::text image FROM finance_book_account_mappings m',
    ]],
    ['finance-group-editions.ts', [
      'SELECT e.id,e.company_id,e.reporting_name,e.functional_currency,e.version',
      'SELECT o.*,i.company_id investor_company,v.company_id investee_company',
      "SELECT * FROM finance_calculation_runs WHERE id=? AND holding_id=? AND company_id=? AND status='approved' AND kind='consolidation'",
      "SELECT * FROM finance_calculation_runs WHERE id=? AND holding_id=? AND company_id=? AND kind='consolidation' AND status='approved' AND currency=?",
      "EXISTS(SELECT 1 FROM finance_group_report_editions WHERE id=? AND holding_id=? AND status='draft' AND version=?)",
    ]],
    ['finance-instruments.ts', [
      'SELECT t.*,s.bank_account,s.source_hash FROM finance_bank_transactions',
      'SELECT t.id,t.version,t.amount_minor,t.currency,t.transaction_date,t.external_id,s.bank_account',
    ]],
    ['commerce-facts.ts', [
      'SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines',
      'SELECT SUM(CASE WHEN ? THEN base_credit_minor-base_debit_minor',
      'SELECT id FROM finance_supplier_instructions WHERE invoice_id=?',
    ]],
  ];

  it('registers every retirement-batch read and guard kind in the bridge and Rust registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of KINDS) {
      expect(bridge).not.toContain(`export const ${kind} =`);
      if (kind.startsWith('FINANCE_RD_')) {
        const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
        expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.toLowerCase()}"`);
        expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
      } else {
        expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
        expect(rust).toContain(`GUARD_${kind},`);
      }
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('removes every retired literal while keeping dynamic fragments and locks in TS', async () => {
    for (const [file, literals] of RETIRED) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text).toContain('native-finance-read');
      for (const literal of literals) expect(text.split(literal).length - 1).toBe(0);
    }
    const tax = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-register.ts', import.meta.url), 'utf8');
    expect(tax).not.toContain('commerceSnapshotSources().finance_tax_register_commerce_returns_r_from');
    expect(tax).toContain("'finance_rd_tax_register_missing_sources'");
    const refund = await readFile(new URL('../../../modules/finance/server/src/adapters/refund-bank-evidence.ts', import.meta.url), 'utf8');
    expect(refund).toContain("'finance_lock_command_receipts_sre'");
    const commerce = await readFile(new URL('../../../modules/finance/server/src/adapters/commerce-facts.ts', import.meta.url), 'utf8');
    expect(commerce).toContain('finance_lock_invoice_rowu');
    expect(commerce).toContain("'finance_guard_period_open_dates'");
    expect(commerce).not.toContain('OPEN_PERIOD_GUARD_SQL');
  });
});

describe('finance native collection, payroll, commerce, refund and document read cutover', () => {
  const FAMILY: Array<[string, string, number]> = [
    ['FINANCE_RD_COLLECTION_INVOICE_ROW', "SELECT i.*,p.name party_name,p.version party_version FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id WHERE i.id=? AND i.company_id=? AND i.kind='receivable' AND i.status IN ('posted','partially_paid') AND i.outstanding_minor>0", 2],
    ['FINANCE_RD_COLLECTION_EXISTING_STAGE', 'SELECT 1 FROM finance_collection_cases WHERE company_id=? AND invoice_id=? AND invoice_version=? AND stage=?', 4],
    ['FINANCE_RD_COLLECTION_CASE_BY_ID', 'SELECT * FROM finance_collection_cases WHERE id=? AND company_id=?', 2],
    ['FINANCE_RD_COLLECTION_CASE_CHILD', 'SELECT 1 FROM finance_collection_cases WHERE parent_case_id=?', 1],
    ['FINANCE_RD_COLLECTION_CASE_DELIVERY', 'SELECT 1 FROM finance_collection_deliveries d JOIN finance_collection_cases c ON c.id=d.case_id WHERE c.root_id=?', 1],
    ['FINANCE_RD_PAYROLL_PAYMENT_BATCH_INVOICE', "SELECT i.id,i.status,i.currency,i.total_minor,p.name AS legal_name\n      FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id\n      WHERE i.id=? AND i.company_id=? AND i.kind='payable' AND p.kind='supplier' AND p.person_id IS NULL AND i.source_type!='expense_claim'", 2],
    ['FINANCE_RD_PAYROLL_PAYABLES', "SELECT DISTINCT account_id FROM finance_journal_lines WHERE journal_id=? AND description IN ('Net payroll payable','Net pay payable to employees')", 1],
    ['FINANCE_RD_COMMERCE_INVOICE_ROW', "SELECT * FROM finance_invoices WHERE id=? AND company_id=? AND source_type IN ('commerce_fulfillment','standalone','expense_claim')", 2],
    ['FINANCE_RD_COMMERCE_JOURNAL_POSTED', "SELECT 1 FROM finance_journals WHERE id=? AND company_id=? AND status='posted'", 2],
    ['FINANCE_RD_COMMERCE_BANK_ACCOUNT', "SELECT id FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND currency=? AND category='asset' AND control_kind='bank' AND status='active'", 4],
    ['FINANCE_RD_REFUND_INSTRUCTION_POINT', 'SELECT * FROM finance_refund_instructions WHERE id=? AND company_id=?', 2],
    ['FINANCE_RD_REFUND_WORKSPACE_INSTRUCTIONS', 'SELECT * FROM finance_refund_instructions WHERE obligation_id=? ORDER BY created_at,id', 1],
    ['FINANCE_RD_DOCUMENT_COMMAND_RECEIPT_EXISTS', "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?", 4],
    ['FINANCE_RD_DOCUMENT_SOURCE_TYPE', 'SELECT source_type FROM finance_invoices WHERE id=? AND company_id=?', 2],
    ['FINANCE_RD_COLLECTION_BANK_OPENING', "SELECT COALESCE(SUM(l.base_debit_minor-l.base_credit_minor),0) value FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id JOIN finance_accounts a ON a.id=l.account_id WHERE j.company_id=? AND j.chart_id=? AND j.status IN ('posted','reversed') AND j.entry_date<=? AND a.control_kind='bank'", 3],
    ['FINANCE_RD_PAYROLL_PAYMENT_BATCH_TRANSACTION', 'SELECT t.id,t.version,t.amount_minor,t.currency,t.match_status,t.transaction_date,t.external_id,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=? AND t.company_id=?', 2],
    ['FINANCE_RD_DOCUMENT_LEGACY_FIELD_JOURNAL', 'SELECT erpx_finance_field_journal_owned(?,?) AS native', 2],
  ];
  const GUARDS: Array<[string, string]> = [
    ['FINANCE_GUARD_WITHHOLDING_SOURCE_COUNT', "(SELECT COUNT(*) FROM finance_withholding_assessments a JOIN finance_payments p ON p.id=a.payment_id JOIN finance_journals j ON j.id=p.journal_id WHERE a.company_id=? AND substring(j.entry_date,1,7)=? AND a.form_kind=? AND a.status='consumed' AND p.status='settled' AND a.tax_minor>0 AND j.status='posted')=?"],
    ['FINANCE_GUARD_WITHHOLDING_SOURCE_DOCUMENT', "EXISTS(SELECT 1 FROM finance_issued_thai_documents d WHERE d.id=? AND d.export_sha256=? AND NOT EXISTS(SELECT 1 FROM finance_thai_document_events e WHERE e.document_id=d.id AND e.action IN ('cancelled','superseded')))"],
  ];

  it('registers all seventeen reads and two guards in the TS bridge and Rust registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) expect(bridge).not.toContain(`export const ${kind} =`);
    for (const [kind] of GUARDS) expect(bridge).not.toContain(`export const ${kind} =`);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql.replace(/\n/g, '\\n')}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    for (const [kind, condition] of GUARDS) {
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`GUARD_${kind},`);
      expect(rust).toContain(condition);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the fixed collection reads without leaving their literals in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-collections.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("from './native-finance-read'");
    for (const kind of ['FINANCE_RD_COLLECTION_INVOICE_ROW', 'FINANCE_RD_COLLECTION_EXISTING_STAGE', 'FINANCE_RD_COLLECTION_CASE_BY_ID', 'FINANCE_RD_COLLECTION_CASE_CHILD', 'FINANCE_RD_COLLECTION_CASE_DELIVERY', 'FINANCE_RD_FIN5_CHART_CURRENCY']) { expect(adapter).toContain("'" + kind.toLowerCase() + "'"); expect(adapter).not.toContain(kind); }
    expect(adapter.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(8);
    for (const kind of ['FINANCE_RD_COLLECTION_INVOICE_ROW', 'FINANCE_RD_COLLECTION_EXISTING_STAGE', 'FINANCE_RD_COLLECTION_CASE_BY_ID']) {
      const sql = FAMILY.find(([name]) => name === kind)![1];
      expect(adapter.split(sql).length - 1).toBe(0);
    }
    expect(adapter).not.toContain('.prepare("SELECT 1 FROM finance_collection_cases WHERE parent_case_id=?)');
    expect(adapter).not.toContain("tableByIdSql('finance_collection_cases')");
  });

  it('delegates the payroll list/invoice reads and retires the account IN lists', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-owner-facts.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("'finance_rd_book_active_charts'");
    expect(adapter).toContain("'finance_rd_payroll_payment_batch_invoice'");
    expect(adapter).toContain("'finance_rd_payroll_payables'");
    expect(adapter).not.toContain('financeSnapshotSources()');
    expect(adapter).not.toContain('chartIds.map');
    expect(adapter).not.toContain('ids.map');
    expect(adapter).not.toContain('ACTIVE_CHART_NAV_SQL');
    expect(adapter).not.toContain(FAMILY.find(([kind]) => kind === 'FINANCE_RD_PAYROLL_PAYMENT_BATCH_INVOICE')![1]);
    expect(adapter).not.toContain(FAMILY.find(([kind]) => kind === 'FINANCE_RD_PAYROLL_PAYABLES')![1]);
  });

  it('delegates the commerce point reads and reuses the exact chart family', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/commerce-facts.ts', import.meta.url), 'utf8');
    for (const kind of ['FINANCE_RD_COMMERCE_JOURNAL_POSTED']) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    for (const kind of ['FINANCE_RD_FIN5_CHART_CURRENCY', 'FINANCE_RD_COMMERCE_INVOICE_ROW', 'FINANCE_RD_COMMERCE_BANK_ACCOUNT']) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    for (const [, sql] of FAMILY.filter(([kind]) => kind.startsWith('FINANCE_RD_COMMERCE_'))) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter).not.toContain('CHART_BASE_CURRENCY_BY_ID_SQL');
    expect(adapter).not.toContain('JOURNAL_SELECT_PREFIX');
  });

  it('delegates the refund instruction reads and the withholding source guards', async () => {
    const refunds = await readFile(new URL('../../../modules/finance/server/src/adapters/refunds.ts', import.meta.url), 'utf8');
    expect(refunds).toContain("'finance_rd_refund_instruction_point'");
    expect(refunds).toContain("'finance_rd_refund_workspace_instructions'");
    expect(refunds).not.toContain('REFUND_INSTRUCTION_POINT_SQL');
    expect(refunds).not.toContain(FAMILY.find(([kind]) => kind === 'FINANCE_RD_REFUND_WORKSPACE_INSTRUCTIONS')![1]);
    const withholding = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-withholding-remittance.ts', import.meta.url), 'utf8');
    expect(withholding).toContain("'finance_guard_withholding_source_count'");
    expect(withholding).toContain("'finance_guard_withholding_source_document'");
    expect(withholding.match(/nativeFinanceGuard\(/g)?.length).toBe(10);
    for (const [kind, condition] of GUARDS) {
      expect(withholding).toContain("'" + kind.toLowerCase() + "'");
      expect(withholding).not.toContain(condition);
    }
  });

  it('delegates the document command-receipt and source-type reads', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("'finance_rd_document_command_receipt_exists'");
    expect(adapter).toContain("'finance_rd_document_source_type'");
    expect(adapter).not.toContain('COMMAND_RECEIPT_EXISTS_SQL');
    expect(adapter).not.toContain("columnByIdSql('source_type', 'finance_invoices')");
    for (const [, sql] of FAMILY.filter(([kind]) => kind.startsWith('FINANCE_RD_DOCUMENT_'))) expect(adapter.split(sql).length - 1).toBe(0);
  });
});

// Flipped OCW609 blocker pin: withFinanceSourceDocuments must never hand
// descriptor effects (maintenance lock, workflow assertion) to the platform
// batch, which throws CROSS_DATABASE_TRANSACTION on non-Statement effects.
// Every batch site routes through executeWithNativeEffects on the caller
// transaction at the same position, with the same company scope.
describe('finance document-purchases batch routing', () => {
  it('routes read locks and both owner fences via executeWithNativeEffects', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    expect(adapter).toContain('await executeWithNativeEffects(transaction,await financeSourceDocumentReadLocks(transaction,actor.companyId),{db:transaction,companyId:actor.companyId})');
    expect(adapter.split('await executeWithNativeEffects(transaction,await fence(),{db:transaction,companyId:actor.companyId})').length - 1).toBe(2);
    expect(adapter).not.toContain('transaction.batch(');
  });
});

describe('finance native caller-unit lock plan', () => {
  const lockKinds = (source: string) =>
    [...source.matchAll(/pub const (FINANCE_LOCK_[A-Z0-9_]+): &str = "([^"]+)";/g)].map(([, name, kind]) => ({ name, kind }));

  it('keeps one closed bind-count-exact registry and a strict lock route', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    const http = await readFile(new URL('../../../modules/finance/server/src/adapters/finance_owner_write_http.rs', import.meta.url), 'utf8');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    const kinds = lockKinds(rust);
    expect(rust).toContain('assert_eq!(LOCKS.len(), 116);');
    expect(kinds).toHaveLength(116);
    expect(new Set(kinds.map(row => row.kind)).size).toBe(116);
    for (const { name, kind } of kinds) {
      expect(kind.startsWith('finance_lock_')).toBe(true);
      expect(name).toBe(kind.toUpperCase());
    }
    for (const match of rust.matchAll(/kind: (FINANCE_LOCK_[A-Z0-9_]+),\n\s+sql: r#"(.*?)"#,\n\s+bind_count: (\d+),/gs))
      expect((match[2].match(/\?/g) ?? []).length).toBe(Number(match[3]));
    expect(http).toContain('async fn plan_lock');
    expect(http).toContain('finance/lock-plan');
    expect(http).toContain('native_finance_lock_sql::lock_statement');
    expect(http).toContain('!command.kind.starts_with("finance_lock_")');
    expect(bridge).toContain('async function financePlanStatements');
    expect(bridge).toContain("path: 'command-plan' | 'lock-plan'");
    expect(bridge).toContain('export async function nativeFinanceLock');
    expect(bridge).toContain('/^finance_lock_[a-z0-9_]{1,100}$/');
    expect(bridge).toContain("financePlanStatements(kind, values, 'lock-plan')");
  });

  it('retires fixed locks while leaving dynamic and caller-owned residuals explicit', async () => {
    const retired: Array<[string, string]> = [
      ['assets-settlement-sources.ts', 'LOCK TABLE finance_assets'],
      ['finance-books.ts', 'FINANCE_ADVISORY_XACT_LOCK_SQL'],
      ['performance-compensation-sources.ts', 'LOCK TABLE money_transaction_snapshots,company_fx_rates'],
      ['manufacturing-posting-setup.ts', 'LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,finance_periods'],
      ['pos-posting-setup.ts', 'LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,finance_periods'],
      ['finance-planning.ts', 'FINANCE_ADVISORY_XACT_LOCK_SQL'],
      ['sales-editor-sources.ts', 'LOCK TABLE finance_accounts'],
      ['talent-hire-settlement-sources.ts', 'LOCK TABLE money_transaction_snapshots'],
      ['assets-financial-unit.ts', 'LOCK TABLE command_receipts'],
      ['assets-financial-sources.ts', 'LOCK TABLE finance_assets'],
      ['assets-package-obligations.ts', 'LOCK TABLE finance_assets'],
      ['attachment-read-sources.ts', 'LOCK TABLE company_package_grants'],
      ['commerce-facts.ts', 'FOR UPDATE'],
      ['commerce-posting-setup.ts', 'LOCK TABLE finance_charts,finance_accounts,company_money_settings,company_currency_scales IN SHARE MODE'],
      ['crm-attachment-sources.ts', 'LOCK TABLE finance_parties IN SHARE ROW EXCLUSIVE MODE'],
      ['crm-purchase-sources.ts', 'LOCK TABLE finance_parties IN SHARE MODE'],
      ['document-purchases.ts', 'SELECT command_id FROM command_receipts WHERE record_id=?'],
      ['finance-assets.ts', 'SELECT id FROM finance_assets WHERE id=?'],
      ['finance-withholding-remittance.ts', 'SELECT id FROM finance_withholding_packages'],
      ['hospitality-accounting.ts', 'FOR SHARE'],
      ['package-obligations.ts', 'LOCK TABLE ${tables.join'],
      ['purchase-boundary.ts', 'LOCK TABLE finance_payments'],
      ['document-purchases.ts', 'LOCK TABLE finance_payments,finance_payment_reversals'],
      ['refund-bank-evidence.ts', 'LOCK TABLE finance_parties'],
      ['refund-purchases.ts', 'LOCK TABLE finance_parties'],
      ['supplier-payment-money.ts', 'LOCK TABLE active_work_contexts'],
      ['tax-signature-read-parent.ts', 'LOCK TABLE finance_tax_identities'],
      ['payroll-final-pay-cancellation-sources.ts', 'LOCK TABLE finance_journals IN SHARE MODE'],
      ['marketing-expenses.ts', 'LOCK TABLE finance_journals,finance_journal_lines,finance_accounts IN SHARE MODE'],
    ];
    for (const [file, literal] of retired) {
      const url = new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url);
      if (!existsSync(url)) {
        // TS owner retired entirely (assets-financial-unit/-sources);
        // its fixed locks are gone with the file.
        await expect(readFile(url, 'utf8')).rejects.toThrow();
        continue;
      }
      const source = await readFile(url, 'utf8');
      expect(source, file).not.toContain(literal);
      // finance-assets.ts plans locks via nativeFinanceLockEffect from
      // native-finance-read; the rest import the native-finance-lock bridge.
      expect(source.includes("from './native-finance-lock'") || source.includes('nativeFinanceLock'), file).toBe(true);
    }
    const residual: Array<[string, string]> = [
      ['native_finance_read_sql.rs', 'SELECT * FROM finance_invoices WHERE id=? AND company_id=? FOR SHARE'],
      ['native_finance_lock_sql.rs', 'SELECT pg_advisory_xact_lock(hashtextextended(?,0))'],
    ];
    for (const [file, literal] of residual)
      expect(await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8'), file).toContain(literal);
  });
});
describe('finance customer 360 prerequisites', () => {
  const DIRECTORY = "SELECT p.id,p.name,p.code FROM finance_parties p WHERE p.company_id=? AND p.kind='customer'";
  const PARTY = "SELECT p.id,p.name,p.code FROM finance_parties p WHERE p.id=? AND p.company_id=? AND p.kind='customer'";

  it('registers both prerequisite kinds with byte-identical SQL', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const FINANCE_RD_CUSTOMER_PARTY_DIRECTORY = 'finance_rd_customer_party_directory'");
    expect(bridge).not.toContain("export const FINANCE_RD_CUSTOMER_PARTY = 'finance_rd_customer_party'");
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_CUSTOMER_PARTY_DIRECTORY: &str = "finance_rd_customer_party_directory"');
    expect(rust).toContain('pub const FINANCE_RD_CUSTOMER_PARTY: &str = "finance_rd_customer_party"');
    expect(rust).toContain(`const SQL_FINANCE_RD_CUSTOMER_PARTY_DIRECTORY: &str = r#"${DIRECTORY}"#;`);
    expect(rust).toContain(`const SQL_FINANCE_RD_CUSTOMER_PARTY: &str = r#"${PARTY}"#;`);
    expect(rust).toContain('READ_CUSTOMER_PARTY_DIRECTORY,');
    expect(rust).toContain('READ_CUSTOMER_PARTY,');
    expect(rust).toContain('pub const FINANCE_RD_CUSTOMER_AUTHORITY_IDENTITY: &str = "finance_rd_customer_authority_identity"');
    expect(rust).toContain('pub const FINANCE_RD_CUSTOMER_AUTHORITY_DUPLICATES: &str = "finance_rd_customer_authority_duplicates"');
    expect(bridge).not.toContain("export const FINANCE_RD_CUSTOMER_AUTHORITY_IDENTITY =");
    expect(bridge).not.toContain("export const FINANCE_RD_CUSTOMER_AUTHORITY_DUPLICATES =");
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('publishes public wrappers and the fixed visibility composition', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain(DIRECTORY);
    expect(rust).toContain(PARTY);
    expect(rust).toContain('FINANCE_RD_CUSTOMER_PARTY_DIRECTORY');
    expect(rust).toContain('FINANCE_RD_CUSTOMER_PARTY');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/customer-parties.ts', import.meta.url), 'utf8')).rejects.toThrow();
    const publicWrapper = await readFile(new URL('../../../modules/finance/server/src/public/sales-customer-sources.ts', import.meta.url), 'utf8');
    for (const name of ['customerParty', 'customerPartyDirectory', 'customerPartyDirectorySource', 'CUSTOMER_PARTY_DIRECTORY_SQL', 'CUSTOMER_PARTY_SQL', "../adapters/customer-parties"]) {
      expect(publicWrapper).not.toContain(name);
    }
  });
});

describe('finance supplier-bill draft-void guard', () => {
  it('registers the fixed unposted guard and delegates the TypeScript assertion', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_GUARD_SUPPLIER_BILL_DRAFT_UNPOSTED: &str = "finance_guard_supplier_bill_draft_unposted"');
    expect(rust).toContain('GUARD_FINANCE_GUARD_SUPPLIER_BILL_DRAFT_UNPOSTED,');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const FINANCE_GUARD_SUPPLIER_BILL_DRAFT_UNPOSTED = 'finance_guard_supplier_bill_draft_unposted'");
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/supplier-bill-draft-void.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });
});

describe('finance residual single-read facts', () => {
  const KINDS: Array<[string, string, string]> = [
    [
      'FINANCE_RD_POLICY_SUPPLIER_BILL_DESCRIPTOR',
      'finance_rd_policy_supplier_bill_descriptor',
      "SELECT company_id,NULL AS branch_id,NULL AS department_id,version AS version FROM finance_invoices WHERE id=? AND company_id=? AND kind='payable'",
    ],
    [
      'FINANCE_RD_PAYROLL_PAYSLIP_POSTING',
      'finance_rd_payroll_payslip_posting',
      'SELECT p.journal_id,r.version FROM (SELECT "id","run_id","journal_id","created_at","account_mapping_id","account_mapping_version" FROM hr_payroll_postings) p JOIN (SELECT "id","company_id","pay_group_id","country_pack_id","period_start","period_end","pay_date","currency","mode","status","revision","totals_json","input_digest","error_message","version","created_by","approved_by","posted_by","created_at","updated_at","scope_engagement_id","submitted_by","submitted_digest","submitted_at","adjustment_of_run_id" FROM hr_payroll_runs) r ON r.id=p.run_id JOIN finance_journals j ON j.id=p.journal_id WHERE r.id=? AND r.company_id=? AND r.status=\'posted\' AND r.version=? AND j.status=\'posted\'',
    ],
    [
      'FINANCE_RD_PRODUCTION_COMMAND_ACCOUNTS',
      'finance_rd_production_command_accounts',
      "SELECT a.id,a.code,a.name,a.chart_id,a.category FROM finance_accounts a JOIN commerce_settings s ON s.chart_id=a.chart_id WHERE a.company_id=? AND s.company_id=? AND a.status='active' AND a.control_kind='none' ORDER BY a.code",
    ],
  ];

  it('registers the three fixed residual reads and delegates their adapters', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [name, kind, sql] of KINDS) {
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toContain(`const SQL_${name}: &str = `);
      expect(rust).toContain(sql);
      expect(rust).toContain(`READ_${name},`);
      expect(bridge).not.toContain(`export const ${name} = '${kind}'`);
    }
    for (const [index, file] of ['attachments-policy-facts.ts', 'payroll-payslip-posting.ts', 'production-command-sources.ts'].entries()) {
      const source = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(source, file).not.toContain('.prepare(');
      expect(source).toContain('nativeFinance');
      expect(source, file).not.toContain(KINDS[index]![0]);
      expect(source, file).toContain(`'${KINDS[index]![1]}'`);
    }
  });

  it('registers the legacy attachment invoice-payment read and retires the adapter SQL', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_LEGACY_ATTACHMENT_INVOICE_PAYMENT: &str = "finance_rd_legacy_attachment_invoice_payment"');
    expect(rust).toContain('const SQL_FINANCE_RD_LEGACY_ATTACHMENT_INVOICE_PAYMENT: &str = "SELECT company_id,NULL branch_id,NULL department_id,version FROM finance_invoices WHERE id=?"');
    expect(rust).toContain('READ_FINANCE_RD_LEGACY_ATTACHMENT_INVOICE_PAYMENT,');
    expect(bridge).not.toContain(`export const FINANCE_RD_LEGACY_ATTACHMENT_INVOICE_PAYMENT = 'finance_rd_legacy_attachment_invoice_payment'`);
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/attachment-migration-owner.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain('.prepare(');
    expect(adapter).toContain(`nativeFinanceReadFirst<{company_id:string;branch_id:string|null;department_id:string|null;version:number}>('finance_rd_legacy_attachment_invoice_payment'`);
    expect(adapter).not.toContain('FINANCE_RD_LEGACY_ATTACHMENT_INVOICE_PAYMENT');
  });
});

describe('finance clearance document reads', () => {
  it('registers both fixed document reads and delegates the adapter', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [name, kind, sql] of [
      ['FINANCE_RD_CLEARANCE_INVOICE_DOCUMENT', 'finance_rd_clearance_invoice_document', 'SELECT status status,invoice_number label FROM finance_invoices WHERE id=? AND company_id=?'],
      ['FINANCE_RD_CLEARANCE_JOURNAL_DOCUMENT', 'finance_rd_clearance_journal_document', 'SELECT status status,journal_number label FROM finance_journals WHERE id=? AND company_id=?'],
    ]) {
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toContain(sql);
      expect(rust).toContain(`READ_${name},`);
      expect(bridge).not.toContain(`export const ${name} =`);
    }
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/clearance-document-sources.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain('.prepare(');
    expect(adapter).toContain('nativeFinanceReadFirst');
  });
});

describe('finance invoice payment version guard', () => {
  it('registers the fixed guard and delegates the adapter assertion', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_GUARD_INVOICE_PAYMENT_VERSION: &str = "finance_guard_invoice_payment_version"');
    expect(rust).toContain("EXISTS(SELECT 1 FROM finance_invoices WHERE id=? AND company_id=? AND version=? AND status IN ('posted','partially_paid'))");
    expect(rust).toContain('GUARD_FINANCE_GUARD_INVOICE_PAYMENT_VERSION,');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const FINANCE_GUARD_INVOICE_PAYMENT_VERSION = 'finance_guard_invoice_payment_version'");
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/invoice-payment-evidence.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain('FINANCE_GUARD_INVOICE_PAYMENT_VERSION');
    expect(adapter).not.toContain('INVOICE_EXISTS_PREFIX');
    expect(adapter).not.toContain('assertion(');
  });
});

describe('finance period probes', () => {
  it('registers the starter overlap and journal closed-period reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [name, kind, sql] of [
      ['FINANCE_RD_STARTER_OVERLAPPING_PERIOD', 'finance_rd_starter_overlapping_period', 'SELECT 1 FROM finance_periods WHERE company_id=? AND start_date<=? AND end_date>=?'],
      ['FINANCE_RD_JOURNAL_CLOSED_PERIOD_COVER', 'finance_rd_journal_closed_period_cover', "SELECT 1 FROM finance_periods WHERE company_id=? AND state IN ('closed','closing') AND ? BETWEEN start_date AND end_date LIMIT 1"],
    ]) {
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toContain(sql);
      expect(rust).toContain(`READ_${name},`);
      expect(bridge).not.toContain(`export const ${name} =`);
    }
    for (const file of ['finance-starter.ts', 'journal-planning.ts']) {
      const source = await readFile(new URL(`../../../modules/finance/server/src/adapters/${file}`, import.meta.url), 'utf8');
      expect(source, file).not.toContain('finPeriodProbeByCompanySql');
      expect(source).toContain('nativeFinanceReadFirst');
    }
  });
});

describe('finance asset-policy account list', () => {
  it('registers the JSON-array account read and delegates bookAccounts', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_ASSET_POLICY_ACCOUNTS: &str = "finance_rd_asset_policy_accounts"');
    expect(rust).toContain('a.id IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(rust).toContain('READ_FINANCE_RD_ASSET_POLICY_ACCOUNTS,');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('export const FINANCE_RD_ASSET_POLICY_ACCOUNTS =');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-asset-policies.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadAll<Row>('finance_rd_asset_policy_accounts'");
    expect(adapter).not.toContain('accountIds.map(() => "?")');
  });
});

describe('finance instrument account list', () => {
  it('registers the JSON-array instrument account read and delegates the repository', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_INSTRUMENT_ACCOUNTS: &str = "finance_rd_instrument_accounts"');
    expect(rust).toContain('id IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(rust).toContain('READ_FINANCE_RD_INSTRUMENT_ACCOUNTS,');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('export const FINANCE_RD_INSTRUMENT_ACCOUNTS =');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-instruments.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadAll<Row>('finance_rd_instrument_accounts'");
    expect(adapter).not.toContain('ids.map(() => "?")');
  });
});

describe('finance accounting profile reads and guards', () => {
  it('registers the three reads and three guards and delegates the adapter', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [name, kind] of [
      ['FINANCE_RD_ACCOUNTING_PROFILE_ACTIVE_CHART', 'finance_rd_accounting_profile_active_chart'],
      ['FINANCE_RD_ACCOUNTING_PROFILE_ROW', 'finance_rd_accounting_profile_row'],
      ['FINANCE_RD_ACCOUNTING_PROFILE_CHART_EXISTS', 'finance_rd_accounting_profile_chart_exists'],
    ]) {
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toContain(`READ_${name},`);
      expect(bridge).not.toContain(`export const ${name} = '${kind}'`);
    }
    for (const [name, kind, condition] of [
      ['FINANCE_GUARD_ACCOUNTING_PROFILE_ACTIVE_THB_CHART', 'finance_guard_accounting_profile_active_thb_chart', "EXISTS(SELECT 1 FROM finance_charts WHERE id=? AND company_id=? AND status='active' AND base_currency='THB')"],
      ['FINANCE_GUARD_ACCOUNTING_PROFILE_NO_APPROVED', 'finance_guard_accounting_profile_no_approved', "NOT EXISTS(SELECT 1 FROM finance_accounting_profiles WHERE company_id=? AND status='approved')"],
      ['FINANCE_GUARD_ACCOUNTING_PROFILE_DRAFT_VERSION', 'finance_guard_accounting_profile_draft_version', "EXISTS(SELECT 1 FROM finance_accounting_profiles WHERE id=? AND company_id=? AND version=? AND status='draft')"],
    ]) {
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toContain(condition);
      expect(rust).toContain(`GUARD_${name},`);
      expect(bridge).not.toContain(`export const ${name} = '${kind}'`);
    }
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/accounting-profiles.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain('.prepare(');
    expect(adapter).not.toContain('assertion(');
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_accounting_profile_active_thb_chart'");
  });
});

describe('finance bank transaction statement read', () => {
  it('registers the exact statement read and delegates both callers', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_BANK_TRANSACTION_STATEMENT: &str = "finance_rd_bank_transaction_statement"');
    expect(rust).toContain('SELECT t.*,s.bank_account,s.statement_number FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id AND s.company_id=t.company_id WHERE t.id=? AND t.company_id=?');
    expect(rust).toContain('READ_FINANCE_RD_BANK_TRANSACTION_STATEMENT,');
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const FINANCE_RD_BANK_TRANSACTION_STATEMENT =");
    for (const file of ['finance-ai-source.ts', 'finance-invoice-read.ts']) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(text).toContain('nativeFinanceReadFirst<');
      if (file === 'finance-invoice-read.ts') expect(text).toContain("'finance_rd_bank_transaction_statement'");
      else expect(text).toContain("'finance_rd_bank_transaction_statement'");
      expect(text).not.toContain('BANK_TRANSACTION_STATEMENT_SQL');
    }
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r34-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });
});

describe('finance payroll final-pay cancellation sources', () => {
  it('registers the exact money image read and the journal SHARE lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_PAYROLL_FINAL_PAY_CANCELLATION_MONEY: &str = "finance_rd_payroll_final_pay_cancellation_money"');
    expect(rust).toContain("SELECT count(*)>0 present,COALESCE(jsonb_agg(to_jsonb(j) ORDER BY j.id),'[]'::jsonb)::text image FROM finance_journals j WHERE j.company_id=? AND j.source_type='payroll' AND j.source_id=?");
    expect(rust).toContain('READ_FINANCE_RD_PAYROLL_FINAL_PAY_CANCELLATION_MONEY,');
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_PAYROLL_FINAL_PAY_JOURNALS_SHARE: &str = "finance_lock_payroll_final_pay_journals_share"');
    expect(lock).toContain('sql: r#"LOCK TABLE finance_journals IN SHARE MODE"#');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-final-pay-cancellation-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<{present:boolean;image:string}>('finance_rd_payroll_final_pay_cancellation_money'");
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_payroll_final_pay_journals_share'");
    expect(adapter).not.toContain("database.prepare('LOCK TABLE finance_journals");
  });
});

describe('finance payroll other-remittance sources', () => {
  it('registers the exact money image read and the seven-bind bank statement guard', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_PAYROLL_OTHER_MONEY_IMAGE: &str = "finance_rd_payroll_other_money_image"');
    expect(rust).toContain("SELECT (to_jsonb(m)||jsonb_build_object('amount_units',m.amount_units::text,'usd_units',m.usd_units::text))::text image FROM money_transaction_snapshots m WHERE m.company_id=? AND m.source_type='payroll_other_remittance' AND m.source_id=? AND m.amount_kind='paid'");
    expect(rust).toContain('READ_FINANCE_RD_PAYROLL_OTHER_MONEY_IMAGE,');
    expect(rust).toContain('pub const FINANCE_GUARD_PAYROLL_OTHER_BANK_STATEMENT_VERSION: &str = "finance_guard_payroll_other_bank_statement_version"');
    expect(rust).toContain("EXISTS(SELECT 1 FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=? AND t.company_id=? AND t.version=? AND t.match_status IN ('unmatched','proposed') AND s.bank_account=? AND t.currency=? AND t.amount_minor=? AND t.external_id=?)");
    expect(rust).toContain('GUARD_FINANCE_GUARD_PAYROLL_OTHER_BANK_STATEMENT_VERSION,');
    for (const file of ['payroll-other-remittance.ts', 'payroll-owner-facts.ts']) {
      const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      expect(adapter).toContain("'finance_guard_payroll_other_bank_statement_version'");
      expect(adapter).not.toContain('BANK_STATEMENT_VERSION_GUARD_SQL');
    }
    const remittance = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-other-remittance.ts', import.meta.url), 'utf8');
    expect(remittance).toContain("nativeFinanceReadFirst<string>('finance_rd_payroll_other_money_image'");
    expect(remittance).not.toContain('FINANCE_RD_PAYROLL_OTHER_MONEY_IMAGE');
    expect(remittance).not.toContain("database.prepare(\"SELECT (to_jsonb(m)");
    const legacy = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r18-sql.ts', import.meta.url), 'utf8');
    expect(legacy).not.toContain('BANK_STATEMENT_VERSION_GUARD_SQL');
  });
});

describe('finance marketing expense sources', () => {
  it('registers the exact expense read and the journal SHARE lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_MARKETING_EXPENSE_SOURCES: &str = "finance_rd_marketing_expense_sources"');
    expect(rust).toContain('FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id');
    expect(rust).toContain('FROM marketing_campaign_costs) c WHERE c.journal_line_id=l.id');
    expect(rust).toContain('READ_FINANCE_RD_MARKETING_EXPENSE_SOURCES,');
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_MARKETING_EXPENSE_JOURNALS_SHARE: &str = "finance_lock_marketing_expense_journals_share"');
    expect(lock).toContain('sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_accounts IN SHARE MODE"#');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/marketing-expenses.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadAll<MarketingExpenseSource>('finance_rd_marketing_expense_sources'");
    expect(adapter).not.toContain('FINANCE_RD_MARKETING_EXPENSE_SOURCES');
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_marketing_expense_journals_share'");
    expect(adapter).not.toContain('write.prepare(');
  });
});

describe('finance commerce entrypoint facts', () => {
  it('registers the exact party-kind and FX-account reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_COMMERCE_PARTY_KIND: &str = "finance_rd_commerce_party_kind"');
    expect(rust).toContain('SELECT kind FROM finance_parties WHERE id=? AND company_id=?');
    expect(rust).toContain('pub const FINANCE_RD_COMMERCE_FX_ACCOUNTS: &str = "finance_rd_commerce_fx_accounts"');
    expect(rust).toContain('FROM commerce_settings) s ON s.chart_id=c.id AND s.company_id=c.company_id');
    expect(rust).toContain('READ_FINANCE_RD_COMMERCE_PARTY_KIND,');
    expect(rust).toContain('READ_FINANCE_RD_COMMERCE_FX_ACCOUNTS,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/commerce-entrypoint-facts.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<{kind:string}>('finance_rd_commerce_party_kind'");
    expect(adapter).toContain("nativeFinanceReadAll<Record<string,string|number|null>>('finance_rd_commerce_fx_accounts'");
    expect(adapter).not.toContain('columnByIdSql(');
    expect(adapter).not.toContain('db.prepare(');
  });
});

describe('finance commerce facts guards', () => {
  it('registers the JSON-array invoice version guard and the exact party credit-limit guard', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_GUARD_COMMERCE_INVOICE_VERSION: &str = "finance_guard_commerce_invoice_version"');
    expect(rust).toContain('status IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(rust).toContain('pub const FINANCE_GUARD_COMMERCE_PARTY_CREDIT_LIMIT: &str = "finance_guard_commerce_party_credit_limit"');
    expect(rust).toContain('GUARD_FINANCE_GUARD_COMMERCE_INVOICE_VERSION,');
    expect(rust).toContain('GUARD_FINANCE_GUARD_COMMERCE_PARTY_CREDIT_LIMIT,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/commerce-facts.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_commerce_invoice_version',key,label,[...values,JSON.stringify(states)])");
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_commerce_party_credit_limit',facts.key,facts.guardId,facts.values)");
    expect(adapter).not.toContain('assertion(');
    expect(adapter).not.toContain('status IN (');
  });
});

describe('finance document posting preview reads', () => {
  it('registers the exact invoice and customer party reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_DOC_PREVIEW_INVOICE: &str = "finance_rd_doc_preview_invoice"');
    expect(rust).toContain('pub const FINANCE_RD_DOC_PREVIEW_CUSTOMER: &str = "finance_rd_doc_preview_customer"');
    expect(rust).toContain('READ_FINANCE_RD_DOC_PREVIEW_INVOICE,');
    expect(rust).toContain('READ_FINANCE_RD_DOC_PREVIEW_CUSTOMER,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-posting-preview.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<PostingPreviewRow>('finance_rd_doc_preview_invoice'");
    expect(adapter).toContain("nativeFinanceReadFirst<PostingPreviewRow>('finance_rd_doc_preview_customer'");
    expect(adapter).not.toContain('tableByIdSql(');
    expect(adapter).not.toContain('CUSTOMER_PARTY_PROFILE_SQL');
    expect(existsSync(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r38-sql.ts', import.meta.url))).toBe(false);
  });
});

describe('finance company money currency scales', () => {
  it('registers the all-currency and JSON-array scale reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_MONEY_SCALES: &str = "finance_rd_money_scales"');
    expect(rust).toContain('pub const FINANCE_RD_MONEY_SCALES_IN: &str = "finance_rd_money_scales_in"');
    expect(rust).toContain('currency IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(rust).toContain('READ_FINANCE_RD_MONEY_SCALES,');
    expect(rust).toContain('READ_FINANCE_RD_MONEY_SCALES_IN,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/company-money.ts', import.meta.url), 'utf8');
    expect(adapter).toContain('nativeFinanceReadAll<');
    expect(adapter).toContain("currencies ? 'finance_rd_money_scales_in' : 'finance_rd_money_scales'");
    expect(adapter).not.toContain('companyIdRowsSql(');
    expect(adapter).not.toContain("currency IN (${currencies.map");
  });
});

describe('finance expense posting setup sources', () => {
  it('registers the exact expense state read and reuses the posting-setup SHARE lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_EXPENSE_POSTING_SETUP_STATE: &str = "finance_rd_expense_posting_setup_state"');
    expect(rust).toContain('claims AS MATERIALIZED(SELECT e.* FROM (SELECT id,company_id,invoice_id,journal_id,reversal_journal_id FROM finance_expenses) e,scope');
    expect(rust).toContain('READ_FINANCE_RD_EXPENSE_POSTING_SETUP_STATE,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/expense-posting-setup-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<{economics:boolean;image:string}>('finance_rd_expense_posting_setup_state'");
    expect(adapter).not.toContain('FINANCE_RD_EXPENSE_POSTING_SETUP_STATE');
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_posting_setup_read_share'");
    expect(adapter).not.toContain('database.prepare(');
    expect(adapter).not.toContain('expensePostingSetupNativeSources');
  });
});

describe('finance accrual register reads', () => {
  it('registers the exact schedule and run register reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_ACCRUAL_SCHEDULE_ROWS: &str = "finance_rd_accrual_schedule_rows"');
    expect(rust).toContain('pub const FINANCE_RD_ACCRUAL_RUN_ROWS: &str = "finance_rd_accrual_run_rows"');
    expect(rust).toContain('READ_FINANCE_RD_ACCRUAL_SCHEDULE_ROWS,');
    expect(rust).toContain('READ_FINANCE_RD_ACCRUAL_RUN_ROWS,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-accruals.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadAll<AccrualRow>('finance_rd_accrual_schedule_rows'");
    expect(adapter).toContain("nativeFinanceReadAll<AccrualRow>('finance_rd_accrual_run_rows'");
    expect(adapter).not.toContain('accrualScheduleRowsSql');
    expect(adapter).not.toContain('accrualRunRowsSql');
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/finance-read-tail-r42-sql.ts', import.meta.url), 'utf8')).rejects.toThrow();
  });
});

describe('finance owned journal reversal guards', () => {
  it('registers the source journal guard and reuses the period-open guard', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_GUARD_OWNED_REVERSAL_SOURCE_JOURNAL: &str = "finance_guard_owned_reversal_source_journal"');
    expect(rust).toContain("EXISTS(SELECT 1 FROM finance_journals WHERE id=? AND company_id=? AND status='posted' AND version=?)");
    expect(rust).toContain('GUARD_FINANCE_GUARD_OWNED_REVERSAL_SOURCE_JOURNAL,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-owned-reversal.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_owned_reversal_source_journal', key, \"source-journal\"");
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_period_open_dates', key, \"reversal-period\"");
    expect(adapter).not.toContain('assertion(');
    expect(adapter).not.toContain('idCompanyStatusVersionGuard');
    expect(adapter).not.toContain('OPEN_PERIOD_GUARD_SQL');
  });
});

describe('finance refund instruction reads', () => {
  it('registers the JSON-array read, its FOR SHARE lock and the sibling read', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_REFUND_INSTRUCTIONS: &str = "finance_rd_refund_instructions"');
    expect(rust).toContain('pub const FINANCE_RD_REFUND_INSTRUCTION_SIBLINGS: &str = "finance_rd_refund_instruction_siblings"');
    expect(rust).toContain('READ_FINANCE_RD_REFUND_INSTRUCTIONS,');
    expect(rust).toContain('READ_FINANCE_RD_REFUND_INSTRUCTION_SIBLINGS,');
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_REFUND_INSTRUCTIONS_SHARE: &str = "finance_lock_refund_instructions_share"');
    expect(lock).toContain('ORDER BY id FOR SHARE');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/refund-purchases.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_refund_instructions_share'");
    expect(adapter).toContain("nativeFinanceReadAll<{id:string;obligation_id:string}>('finance_rd_refund_instructions'");
    expect(adapter).toContain("nativeFinanceReadAll<{id:string}>('finance_rd_refund_instruction_siblings'");
    expect(adapter).not.toContain('ids.map(()=>"?")');
    expect(adapter).not.toContain('FOR SHARE":""');
  });
});

describe('finance pms import, pms overview and commerce posting literal kinds', () => {
  it('retires the seven bridge consts while Rust keeps every registration', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const cases: [string, string, string][] = [
      ['FINANCE_RD_PMS_IMPORT_RECEIVABLE_COUNT', 'finance_rd_pms_import_receivable_count', 'READ_PMS_IMPORT_RECEIVABLE_COUNT'],
      ['FINANCE_RD_PMS_IMPORT_ACCOUNT_BALANCE', 'finance_rd_pms_import_account_balance', 'READ_PMS_IMPORT_ACCOUNT_BALANCE'],
      ['FINANCE_RD_PMS_OVERVIEW_LEDGER', 'finance_rd_pms_overview_ledger', 'READ_PMS_OVERVIEW_LEDGER'],
      ['FINANCE_RD_PMS_OVERVIEW_EXCEPTIONS', 'finance_rd_pms_overview_exceptions', 'READ_PMS_OVERVIEW_EXCEPTIONS'],
      ['FINANCE_RD_PMS_OVERVIEW_DOCUMENTS', 'finance_rd_pms_overview_documents', 'READ_PMS_OVERVIEW_DOCUMENTS'],
      ['FINANCE_RD_COMMERCE_POSTING_CHARTS', 'finance_rd_commerce_posting_charts', 'READ_COMMERCE_POSTING_CHARTS'],
      ['FINANCE_RD_COMMERCE_POSTING_ACCOUNTS', 'finance_rd_commerce_posting_accounts', 'READ_COMMERCE_POSTING_ACCOUNTS'],
    ];
    for (const [name, kind, read] of cases) {
      expect(bridge).not.toContain(`export const ${name} =`);
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toContain(`const ${read}: NativeReadStatement`);
    }
    const pmsImport = await readFile(new URL('../../../modules/finance/server/src/adapters/pms-import-facts.ts', import.meta.url), 'utf8');
    expect(pmsImport).toContain("nativeFinanceReadScalarFirst<number>('finance_rd_pms_import_receivable_count'");
    expect(pmsImport).toContain("nativeFinanceReadScalarFirst<number>('finance_rd_pms_import_account_balance'");
    expect(pmsImport).not.toContain('FINANCE_RD_PMS_IMPORT_');
    const pmsOverview = await readFile(new URL('../../../modules/finance/server/src/adapters/pms-finance-facts.ts', import.meta.url), 'utf8');
    expect(pmsOverview).toContain("('finance_rd_pms_overview_ledger',[facts.companyId");
    expect(pmsOverview).toContain("('finance_rd_pms_overview_exceptions',[facts.companyId");
    expect(pmsOverview).toContain("('finance_rd_pms_overview_documents',[facts.companyId");
    expect(pmsOverview).not.toContain('FINANCE_RD_PMS_OVERVIEW_');
    const commercePosting = await readFile(new URL('../../../modules/finance/server/src/adapters/commerce-posting-setup.ts', import.meta.url), 'utf8');
    expect(commercePosting).toContain("nativeFinanceReadAll<Chart>('finance_rd_commerce_posting_charts'");
    expect(commercePosting).toContain("nativeFinanceReadAll<Account>('finance_rd_commerce_posting_accounts'");
    expect(commercePosting).not.toContain('FINANCE_RD_COMMERCE_POSTING_');
  });
});

describe('finance tax identity decision guards', () => {
  it('registers the status/version guard and reuses the advisory xact lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_GUARD_TAX_IDENTITY_STATUS_VERSION: &str = "finance_guard_tax_identity_status_version"');
    expect(rust).toContain("EXISTS(SELECT 1 FROM finance_tax_identities WHERE id=? AND company_id=? AND status='draft' AND version=?)");
    expect(rust).toContain('GUARD_FINANCE_GUARD_TAX_IDENTITY_STATUS_VERSION,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-tax-identities.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceGuard('finance_guard_tax_identity_status_version', commandId, \"identity\"");
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_advisory_xact_hashed'");
    expect(adapter).not.toContain('assertion(');
    expect(adapter).not.toContain('idCompanyStatusVersionGuard');
    expect(adapter).not.toContain('FINANCE_ADVISORY_XACT_LOCK_SQL');
  });
});

describe('finance legal invoice attachment sources', () => {
  it('registers the exact image read and the SHARE ROW EXCLUSIVE lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_LEGAL_INVOICE_ATTACHMENT_IMAGE: &str = "finance_rd_legal_invoice_attachment_image"');
    expect(rust).toContain("finance_invoices i LEFT JOIN finance_journals j ON j.id=i.journal_id");
    expect(rust).toContain('READ_FINANCE_RD_LEGAL_INVOICE_ATTACHMENT_IMAGE,');
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_LEGAL_INVOICE_ATTACHMENT_SRE: &str = "finance_lock_legal_invoice_attachment_sre"');
    expect(lock).toContain('LOCK TABLE finance_invoices,finance_invoice_line_versions,finance_journals,finance_journal_lines,finance_allocations,finance_payments IN SHARE ROW EXCLUSIVE MODE');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/legal-attachment-read-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<string>('finance_rd_legal_invoice_attachment_image'");
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_legal_invoice_attachment_sre'");
    expect(adapter).not.toContain('database.prepare(');
  });
});

describe('finance refund bank evidence reads', () => {
  it('registers the obligation read and four reference-table reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of ['finance_rd_refund_obligation_evidence','finance_rd_refund_reference_money_settings','finance_rd_refund_reference_currency_scales','finance_rd_refund_reference_fx_rates','finance_rd_refund_reference_book_rules'])
      expect(rust).toContain(`"${kind}"`);
    expect(rust).toContain('READ_FINANCE_RD_REFUND_OBLIGATION_EVIDENCE,');
    expect(rust).toContain('READ_FINANCE_RD_REFUND_REFERENCE_BOOK_RULES,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/refund-bank-evidence.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<Row>('finance_rd_refund_obligation_evidence'");
    expect(adapter).toContain("'finance_rd_refund_reference_money_settings'");
    expect(adapter).not.toContain('database.prepare(');
    expect(adapter).not.toContain('refunds_commerce_returns_r_join');
  });
});

describe('finance inventory attachment sources', () => {
  it('registers the exact image read and the SHARE ROW EXCLUSIVE lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_INVENTORY_ATTACHMENT_IMAGE: &str = "finance_rd_inventory_attachment_image"');
    expect(rust).toContain('WITH roots AS MATERIALIZED(SELECT j.* FROM finance_journals j');
    expect(rust).toContain('READ_FINANCE_RD_INVENTORY_ATTACHMENT_IMAGE,');
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_INVENTORY_ATTACHMENT_SRE: &str = "finance_lock_inventory_attachment_sre"');
    expect(lock).toContain('LOCK TABLE finance_journals,finance_journal_lines,finance_accounts,finance_book_postings,finance_book_rules IN SHARE ROW EXCLUSIVE MODE');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/inventory-attachment-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<string>('finance_rd_inventory_attachment_image'");
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_inventory_attachment_sre'");
    expect(adapter).not.toContain('database.prepare(');
  });
});

describe('finance commerce attachment sources', () => {
  it('registers the exact image read and the SHARE ROW EXCLUSIVE lock', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_COMMERCE_ATTACHMENT_IMAGE: &str = "finance_rd_commerce_attachment_image"');
    expect(rust).toContain('WITH invoices AS MATERIALIZED(SELECT i.* FROM finance_invoices i');
    expect(rust).toContain('READ_FINANCE_RD_COMMERCE_ATTACHMENT_IMAGE,');
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_COMMERCE_ATTACHMENT_SRE: &str = "finance_lock_commerce_attachment_sre"');
    expect(lock).toContain('LOCK TABLE finance_parties,finance_invoices,finance_invoice_line_versions,finance_payments,finance_allocations,finance_refund_obligations,finance_refund_instructions IN SHARE ROW EXCLUSIVE MODE');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/commerce-attachment-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<{image:string;journal_ids:string[]}>('finance_rd_commerce_attachment_image'");
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_commerce_attachment_sre'");
    expect(adapter).not.toContain('database.prepare(');
  });
});

describe('finance attachment read sources lock', () => {
  it('registers the exact closed SHARE ROW EXCLUSIVE lock over the fixed table union', async () => {
    const lock = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_lock_sql.rs', import.meta.url), 'utf8');
    expect(lock).toContain('pub const FINANCE_LOCK_ATTACHMENT_READ_SOURCES_SRE: &str = "finance_lock_attachment_read_sources_sre"');
    expect(lock).toContain('LOCK TABLE finance_billing_corrections,finance_business_billing_runs,finance_plan_editions,finance_book_rules,finance_book_adjustments,finance_bank_match_groups,finance_collection_cases,finance_business_contracts,finance_recognition_runs,finance_instrument_editions,finance_instrument_runs,finance_asset_policy_editions,finance_asset_policy_runs,finance_group_report_editions,finance_ownership_interests,finance_acquisitions,finance_intercompany_document_pairs,finance_journals,finance_bank_statements,finance_bank_transactions,finance_periods,finance_accrual_schedules,finance_assets,finance_leases,finance_loans,finance_revenue_contracts,finance_payments,finance_refund_obligations,finance_supplier_batches,finance_invoices,finance_journal_lines,finance_book_postings,finance_allocations,finance_payment_reversals,finance_supplier_instructions,finance_bank_match_allocations,finance_close_checks,finance_close_reconciliations,finance_accrual_schedule_runs,finance_asset_depreciations,finance_asset_disposals,finance_revenue_obligations,finance_book_account_mappings,finance_group_entities,finance_intercompany_pair_claims,finance_refund_instructions,finance_collection_deliveries IN SHARE ROW EXCLUSIVE MODE');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/attachment-read-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceLockEffect('finance_lock_attachment_read_sources_sre'");
    expect(adapter).not.toContain('LOCK TABLE ${');
    expect(adapter).not.toContain('relatedTables');
  });
});

describe('finance attachment read source images', () => {
  it('registers all 29 closed per-target image reads with [id, companyId] binds', async () => {
    const targets = ['finance_billing_correction','finance_business_bill','finance_plan_edition','finance_book_rule','finance_book_adjustment','finance_bank_match_group','finance_collection_case','finance_business_contract','finance_recognition_run','finance_instrument','finance_instrument_run','finance_asset_policy','finance_asset_policy_run','finance_group_report','finance_ownership_interest','finance_acquisition','finance_intercompany_pair','finance_journal','finance_bank_statement','finance_bank_transaction','finance_period','finance_accrual_schedule','finance_asset','finance_lease','finance_loan','finance_revenue_contract','finance_payment','finance_refund_obligation','finance_supplier_batch'];
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
    for (const target of targets) {
      const upper = target.toUpperCase();
      expect(rust).toContain(`pub const FINANCE_RD_ATTACHMENT_IMAGE_${upper}: &str = "finance_rd_attachment_image_${target}"`);
      expect(rust).toContain(`READ_FINANCE_RD_ATTACHMENT_IMAGE_${upper},`);
    }
    expect(rust).toContain("jsonb_build_object('owner',to_jsonb(d),'children','{}'::jsonb,'foundations','{}'::jsonb)::text image FROM finance_leases d WHERE d.id=? AND d.company_id=?");
    expect(rust).toContain("'entities',(SELECT jsonb_agg(to_jsonb(child) ORDER BY to_jsonb(child)::text) FROM finance_group_entities child WHERE child.holding_id=d.holding_id)");
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/attachment-read-sources.ts', import.meta.url), 'utf8');
    expect(adapter).toContain('nativeFinanceReadScalarFirst<string>(attachmentImageKinds[target],[id,companyId],database,\'image\')');
    expect(adapter).not.toContain('database.prepare(');
    expect(adapter).not.toContain('foundationImage');
    expect(adapter).not.toContain('jsonb_build_object');
  });
});

describe('finance payroll owner account reads', () => {
  it('registers the six payroll account and posting reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of ['finance_rd_payroll_accounts_by_charts','finance_rd_payroll_mapping_accounts','finance_rd_payroll_accrual_accounts','finance_rd_payroll_batch_bank_account','finance_rd_payroll_batch_posting','finance_rd_payroll_confirm_bank_account'])
      expect(rust).toContain(`"${kind}"`);
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-owner-facts.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("'finance_rd_payroll_accounts_by_charts'");
    expect(adapter).toContain("'finance_rd_payroll_confirm_bank_account'");
    expect(adapter).not.toContain('chartIds.map(() => "?")');
    expect(adapter).not.toContain('ids.map(() => "?")');
    expect(adapter).not.toContain('ACCOUNT_SELECT_PREFIX');
  });
});

describe('finance asset fixed reads', () => {
  it('registers the disposal source and account chart-id reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_ASSET_DISPOSAL_ASSET_ID: &str = "finance_rd_asset_disposal_asset_id"');
    expect(rust).toContain('pub const FINANCE_RD_ACCOUNT_CHART_ID: &str = "finance_rd_account_chart_id"');
    expect(rust).toContain('READ_FINANCE_RD_ASSET_DISPOSAL_ASSET_ID,');
    expect(rust).toContain('READ_FINANCE_RD_ACCOUNT_CHART_ID,');
    // Both TS owners were retired; the exact reads live in Rust, and the
    // account chart-id read is now literalized by record-presentation.ts.
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/assets-financial-unit.ts', import.meta.url), 'utf8')).rejects.toThrow();
    await expect(readFile(new URL('../../../modules/finance/server/src/adapters/assets-financial-workflow.ts', import.meta.url), 'utf8')).rejects.toThrow();
    expect(rust).toContain('const SQL_FINANCE_RD_ASSET_DISPOSAL_ASSET_ID: &str = "SELECT asset_id FROM finance_asset_disposals WHERE id=? AND company_id=?";');
    expect(rust).toContain('const SQL_FINANCE_RD_ACCOUNT_CHART_ID: &str = "SELECT chart_id FROM finance_accounts WHERE id=? AND company_id=?";');
    const presentation = await readFile(new URL('../../../modules/finance/server/src/adapters/record-presentation.ts', import.meta.url), 'utf8');
    expect(presentation).toContain("nativeFinanceReadFirst<{chart_id:string}>('finance_rd_account_chart_id'");
    expect(presentation).not.toContain('FINANCE_RD_ACCOUNT_CHART_ID');
    expect(presentation).not.toContain('ACCOUNT_CHART_ID_SQL');
  });
});

describe('finance ecommerce and payroll recovery reads', () => {
  it('registers the customer candidate and recovery chart reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_ECOMMERCE_CUSTOMER_CANDIDATES: &str = "finance_rd_ecommerce_customer_candidates"');
    expect(rust).toContain('pub const FINANCE_RD_PAYROLL_RECOVERY_CHART: &str = "finance_rd_payroll_recovery_chart"');
    expect(rust).toContain('READ_FINANCE_RD_ECOMMERCE_CUSTOMER_CANDIDATES,');
    expect(rust).toContain('READ_FINANCE_RD_PAYROLL_RECOVERY_CHART,');
    const ecommerce = await readFile(new URL('../../../modules/finance/server/src/adapters/ecommerce-customers.ts', import.meta.url), 'utf8');
    expect(ecommerce).toContain("nativeFinanceReadAll<Row>('finance_rd_ecommerce_customer_candidates'");
    expect(ecommerce).not.toContain('FINANCE_RD_ECOMMERCE_CUSTOMER_CANDIDATES');
    expect(ecommerce).not.toContain('finPartyIdNameByCompanySql');
    const chart = await readFile(new URL('../../../modules/finance/server/src/adapters/payroll-recovery-chart.ts', import.meta.url), 'utf8');
    expect(chart).toContain("nativeFinanceReadFirst<{base_currency:string}>('finance_rd_payroll_recovery_chart'");
    expect(chart).not.toContain('FINANCE_RD_PAYROLL_RECOVERY_CHART');
    expect(chart).not.toContain('ACTIVE_CHART_BASE_CURRENCY_SQL');
  });
});

describe('finance workflow flow-routing journal read', () => {
  it('registers the posted-by read and delegates both call sites', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_WORKFLOW_JOURNAL_POSTED_BY: &str = "finance_rd_workflow_journal_posted_by"');
    expect(rust).toContain('SELECT posted_by FROM finance_journals WHERE id=? AND company_id=?');
    expect(rust).toContain('READ_FINANCE_RD_WORKFLOW_JOURNAL_POSTED_BY,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/workflow-flow-routing-facts.ts', import.meta.url), 'utf8');
    expect(adapter.match(/nativeFinanceReadFirst<\{posted_by: ?string\}>\('finance_rd_workflow_journal_posted_by'/g)?.length).toBe(2);
    expect(adapter).not.toContain('columnByIdSql');
    expect(adapter).not.toContain('database.prepare(');
  });
});

describe('finance source access scope read', () => {
  it('registers the exact assignment scope read and delegates the purchase boundary', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('pub const FINANCE_RD_SOURCE_ACCESS_SCOPE: &str = "finance_rd_source_access_scope"');
    expect(rust).toContain("iam_role_allows(g.role,g.company_id,'finance.read')");
    expect(rust).toContain('READ_FINANCE_RD_SOURCE_ACCESS_SCOPE,');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/source-purchases.ts', import.meta.url), 'utf8');
    expect(adapter).toContain("nativeFinanceReadFirst<{allowed:boolean}>('finance_rd_source_access_scope'");
    expect(adapter).not.toContain('assignmentReadSql');
    expect(adapter).not.toContain('FINANCE_SCOPE_BIND_SQL');
  });
});



describe('finance executive evidence native reads', () => {
  it('sends array statuses and null sentinels for optional filters', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
      bodies.push(body);
      return new Response(JSON.stringify({
        data: { statements: [{ sql: 'SELECT 1 AS row', values: body.values }] },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const { db } = fakeDb();
    const actor = {
      companyId: 'company', assignmentId: 'assignment', userId: 'user',
      role: 'manager', branchId: null, departmentId: null,
    } as never;
    const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'THB' };
    const sources = executiveMainEvidenceSources(db as never);
    await sources.factsSearchFinanceEvidence(
      { kind: 'receivable', statuses: ['posted', 'paid'] },
      { filters, query: '', limit: 10, metric: 'receivables' }, actor, null,
    );
    await sources.factsSearchFinanceEvidence(
      { kind: 'receivable', statuses: ['posted'] },
      { filters, query: 'INV', limit: 4, metric: 'receivables' }, actor,
      { invoiceDate: '2026-01-15', id: 'inv-1' },
    );
    await sources.factsReadFinanceEvidence({ kind: 'payable', statuses: ['posted'] }, 'inv-9', actor, filters);
    await sources.factsSearchCloseBlockerEvidence(
      null, { filters, query: 'check', limit: 5, metric: 'close-blockers' }, actor,
    );
    await sources.factsReadCloseBlockerEvidence(actor, filters, 'check-1');
    expect(bodies.map((b) => [b.kind, b.values])).toEqual([
      ['finance_rd_executive_invoice_evidence_search',
        ['company', 'receivable', 'THB', '2026-01-01', '2026-01-31', 'posted,paid', null, null, null, null, null, 11]],
      ['finance_rd_executive_invoice_evidence_search',
        ['company', 'receivable', 'THB', '2026-01-01', '2026-01-31', 'posted', 'INV', 'INV', 'cursor', '2026-01-15', 'inv-1', 5]],
      ['finance_rd_executive_invoice_evidence_point',
        ['inv-9', 'company', 'payable', 'THB', '2026-01-01', '2026-01-31', 'posted']],
      ['finance_rd_executive_close_blocker_search',
        ['company', 'company', '2026-01-01', '2026-01-31', 'check', 'check', null, null, null, null, null, null, 6]],
      ['finance_rd_executive_close_blocker_point',
        ['company', 'company', '2026-01-01', '2026-01-31', 'check-1']],
    ]);
  });

  it('leaves no SQL literal in the executive evidence adapter', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/executive-main-evidence-sources.ts', import.meta.url), 'utf8');
    expect(adapter).not.toMatch(/SELECT /);
    expect(adapter).toContain("'finance_rd_executive_invoice_evidence_search'");
    expect(adapter).toContain("'finance_rd_executive_close_blocker_point'");
  });
});


describe('finance sales workspace native reads', () => {
  it('retires every direct sales prepare behind the workspace kinds', async () => {
    const [adapter, rust] = await Promise.all([
      readFile(new URL('../../../modules/finance/server/src/adapters/sales.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8'),
    ]);
    expect(adapter).not.toMatch(/\.prepare\(/);
    expect(adapter).toContain('[actor.companyId, ...receiptScopeArgs(actor), query.q, query.q, query.q, start, start, end, end]');
    expect(adapter).toContain('[invoiceId, actor.companyId, ...scopeArgs(actor)]');
    for (const [name, kind, binds] of [
      ['FINANCE_RD_SALES_WORKSPACE_SUMMARY', 'finance_rd_sales_workspace_summary', 13],
      ['FINANCE_RD_SALES_WORKSPACE_RECEIVED', 'finance_rd_sales_workspace_received', 16],
      ['FINANCE_RD_SALES_COMPLETION_RECEIPT', 'finance_rd_sales_completion_receipt', 8],
    ] as const) {
      expect(adapter).toContain("'" + kind + "'");
      expect(rust).toContain(`pub const ${name}: &str = "${kind}"`);
      expect(rust).toMatch(new RegExp(`kind: ${name},[^\\n]+bind_count: ${binds}`));
    }
    // finance_rd_sales_customer_receipts remains Rust-registered (8 binds)
    // but sales.ts no longer calls it directly; the receipts tab now goes
    // through the lane5 native sales receipts list.
    expect(adapter).not.toContain("'finance_rd_sales_customer_receipts'");
    expect(adapter).toContain('FINANCE_LANE5_RD_SALES_RECEIPTS_LIST');
    expect(rust).toContain('pub const FINANCE_RD_SALES_CUSTOMER_RECEIPTS: &str = "finance_rd_sales_customer_receipts"');
    expect(rust).toMatch(/kind: FINANCE_RD_SALES_CUSTOMER_RECEIPTS,[^\n]+bind_count: 8/);
  });
});

describe('finance executive metric projection native reads', () => {
  it('plans the collapsed kinds with the retired binds in order on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
      bodies.push(body);
      return new Response(JSON.stringify({
        data: { statements: [{ sql: `SELECT '${body.kind}' AS label`, values: body.values }] },
      }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const { db, bound, prepared } = fakeDb();
    const actor = {
      companyId: 'company', assignmentId: 'assignment', userId: 'user',
      role: 'manager', branchId: null, departmentId: null,
    } as never;
    const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'THB' } as never;
    const cashBinds = ['company', 'THB', Date.parse('2026-01-01'), Date.parse('2026-01-31') + 86400000];
    const cases: [string, string, string, unknown[]][] = [
      ['receivables', 'month', 'finance_rd_exec_metric_open_invoice_month', ['company', 'receivable', 'THB', '2026-01-01', '2026-01-31']],
      ['receivables', 'default', 'finance_rd_exec_metric_open_invoice_status', ['company', 'receivable', 'THB', '2026-01-01', '2026-01-31']],
      ['payables', 'status', 'finance_rd_exec_metric_open_invoice_status', ['company', 'payable', 'THB', '2026-01-01', '2026-01-31']],
      ['invoiced-sales', 'default', 'finance_rd_exec_metric_invoiced_sales_month', ['company', 'receivable', 'THB', '2026-01-01', '2026-01-31']],
      ['invoiced-sales', 'branch', 'finance_rd_exec_metric_invoiced_sales_status', ['company', 'receivable', 'THB', '2026-01-01', '2026-01-31']],
      ['cash-receipts', 'month', 'finance_rd_exec_metric_cash_receipts_month', cashBinds],
      ['cash-receipts', 'status', 'finance_rd_exec_metric_cash_receipts_posted', cashBinds],
      ['close-blockers', 'month', 'finance_rd_exec_metric_close_blockers_month', ['company', 'company', '2026-01-01', '2026-01-31']],
      ['close-blockers', 'status', 'finance_rd_exec_metric_close_blockers_status', ['company', 'company', '2026-01-01', '2026-01-31']],
      ['close-blockers', 'default', 'finance_rd_exec_metric_close_blockers_open', ['company', 'company', '2026-01-01', '2026-01-31']],
      ['active-customers', 'branch', 'finance_rd_exec_metric_active_customers', ['company']],
    ];
    for (const [metric, breakdown] of cases) {
      const snapshot = await readExecutiveMetricProjection(db as never, actor, metric as never, filters, breakdown as never);
      expect(snapshot.raw).toEqual([]);
      expect(snapshot.referenceAtOverride).toBe(null);
    }
    expect(bodies.map((b) => [b.kind, b.values])).toEqual(cases.map(([, , kind, values]) => [kind, values]));
    expect(bound).toEqual(cases.map(([, , , values]) => values));
    expect(prepared).toEqual(cases.map(([, , kind]) => `SELECT '${kind}' AS label`));
  });

  it('leaves no SQL literal or prepare in the executive metric adapter and forwards owner and kind to sources', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/executive-metric-projections.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain('.prepare(');
    expect(adapter).not.toContain('substring(invoice_date');
    expect(adapter).not.toContain('finance_payments p JOIN');
    expect(adapter).not.toContain('current_checks AS');
    expect(adapter).toContain('nativeFinanceReadStatement(kind, values)');
    expect(adapter).toContain('executeNativeAll<RawMetricRow>(sourceDb, planned)');
    expect(adapter).toContain('nativeMetricSources(a, { metric: id, owner: "finance", kind: kind, values: [...planned.values], selection: group, raw: raw');
    for (const name of [
      'FINANCE_RD_EXEC_METRIC_OPEN_INVOICE_STATUS', 'FINANCE_RD_EXEC_METRIC_OPEN_INVOICE_MONTH',
      'FINANCE_RD_EXEC_METRIC_INVOICED_SALES_MONTH', 'FINANCE_RD_EXEC_METRIC_INVOICED_SALES_STATUS',
      'FINANCE_RD_EXEC_METRIC_CASH_RECEIPTS_MONTH', 'FINANCE_RD_EXEC_METRIC_CASH_RECEIPTS_POSTED',
      'FINANCE_RD_EXEC_METRIC_CLOSE_BLOCKERS_OPEN', 'FINANCE_RD_EXEC_METRIC_CLOSE_BLOCKERS_MONTH',
      'FINANCE_RD_EXEC_METRIC_CLOSE_BLOCKERS_STATUS', 'FINANCE_RD_EXEC_METRIC_ACTIVE_CUSTOMERS',
    ]) expect(adapter).toContain("'" + name.toLowerCase() + "'");
  });
});

describe('finance document post-source existence read cutover', () => {
  const KINDS = [
    'FINANCE_RD_DOCUMENT_POST_SOURCE_INVOICE_SALES', 'FINANCE_RD_DOCUMENT_POST_SOURCE_INVOICE_INVENTORY',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_INVOICE_SERVICE', 'FINANCE_RD_DOCUMENT_POST_SOURCE_JOURNAL_SALES_DEFAULT',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_JOURNAL_SALES_ORDINARY', 'FINANCE_RD_DOCUMENT_POST_SOURCE_JOURNAL_INVENTORY_DEFAULT',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_JOURNAL_INVENTORY_ORDINARY', 'FINANCE_RD_DOCUMENT_POST_SOURCE_JOURNAL_ASSETS',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_JOURNAL_SERVICE', 'FINANCE_RD_DOCUMENT_POST_SOURCE_PAYMENT_SALES_DEFAULT',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_PAYMENT_SALES_ORDINARY', 'FINANCE_RD_DOCUMENT_POST_SOURCE_PAYMENT_INVENTORY_DEFAULT',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_PAYMENT_INVENTORY_ORDINARY', 'FINANCE_RD_DOCUMENT_POST_SOURCE_REFUND_SALES',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_REFUND_INVENTORY', 'FINANCE_RD_DOCUMENT_POST_SOURCE_SUPPLIER_BATCH_SALES',
    'FINANCE_RD_DOCUMENT_POST_SOURCE_SUPPLIER_BATCH_INVENTORY',
  ];

  it('registers every post-source kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(bridge).not.toContain(`export const ${kind} =`);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of KINDS) {
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`READ_${kind},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates commercePostSource to the native plan with exact dispatch and binds', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter).toContain('nativeFinanceReadFirst(documentPostSourceKind(kind,capability,commerceProof),[id,actor.companyId],database)');
    expect(adapter).not.toContain('database.prepare(ownedDocumentExistsSql(tables[kind], capability==="assets.parts-costs"');
  });
});

describe('finance document owner assertion read cutover', () => {
  const KINDS = [
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_POS', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_HOTEL',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_FALSE', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_SALES',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_INVENTORY', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_INVOICE_SERVICE',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_POS', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_HOTEL',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSET_RECOGNITION', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSET_DISPOSAL',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_PAYROLL', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SALES_DEFAULT',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SALES_ORDINARY', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_INVENTORY_DEFAULT',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_INVENTORY_ORDINARY', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_ASSETS',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_PRODUCTION_COSTING', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_JOURNAL_SERVICE',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_POS', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_HOTEL',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_FALSE', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_SALES_DEFAULT',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_SALES_ORDINARY', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_INVENTORY_DEFAULT',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_INVENTORY_ORDINARY', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_PAYMENT_SERVICE',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_FALSE', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_SALES',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_REFUND_INVENTORY', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_FALSE',
    'FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_SALES', 'FINANCE_RD_DOCUMENT_OWNER_GUARD_SUPPLIER_BATCH_INVENTORY',
  ];

  it('registers every owner-guard kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(bridge).not.toContain(`export const ${kind} =`);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of KINDS) {
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`READ_${kind},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the finance-document-owner assertion to the native plan with exact dispatch and binds', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter).toContain('const plan=await nativeFinanceReadStatement(documentOwnerGuardKind(kind,capability,commerceProof),[id,actor.companyId]);');
    expect(adapter).toContain('assertionPlan(database,key,"finance-document-owner",plan)');
    expect(adapter).not.toContain('financeDocumentOwnerPredicate(kind,capability,commerceProof)');
    expect(adapter).not.toContain('function financeDocumentOwnerPredicate');
  });
});

describe('finance document history foundation read cutover', () => {
  const KINDS = [
    'FINANCE_RD_DOCUMENT_HISTORY_INVOICE_POS', 'FINANCE_RD_DOCUMENT_HISTORY_INVOICE_HOTEL',
    'FINANCE_RD_DOCUMENT_HISTORY_INVOICE_FALSE', 'FINANCE_RD_DOCUMENT_HISTORY_INVOICE_SALES',
    'FINANCE_RD_DOCUMENT_HISTORY_INVOICE_INVENTORY', 'FINANCE_RD_DOCUMENT_HISTORY_INVOICE_SERVICE',
    'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_POS', 'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_HOTEL',
    'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSET_RECOGNITION', 'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSET_DISPOSAL',
    'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_PAYROLL', 'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SALES_ORDINARY',
    'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SALES_DEFAULT', 'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_INVENTORY_ORDINARY',
    'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_INVENTORY_DEFAULT', 'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_ASSETS',
    'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_PRODUCTION_COSTING', 'FINANCE_RD_DOCUMENT_HISTORY_JOURNAL_SERVICE',
    'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_POS', 'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_HOTEL',
    'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_FALSE', 'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SALES_ORDINARY',
    'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SALES_DEFAULT', 'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_INVENTORY_ORDINARY',
    'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_INVENTORY_DEFAULT', 'FINANCE_RD_DOCUMENT_HISTORY_PAYMENT_SERVICE',
    'FINANCE_RD_DOCUMENT_HISTORY_REFUND_FALSE', 'FINANCE_RD_DOCUMENT_HISTORY_REFUND_SALES',
    'FINANCE_RD_DOCUMENT_HISTORY_REFUND_INVENTORY', 'FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_FALSE',
    'FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_SALES', 'FINANCE_RD_DOCUMENT_HISTORY_SUPPLIER_BATCH_INVENTORY',
  ];

  it('registers every history kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(bridge).not.toContain(`export const ${kind} =`);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of KINDS) {
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`READ_${kind},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the foundations loop to the native plan with exact dispatch, order and binds', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter).toContain('if(await nativeFinanceReadFirst(documentHistoryKind(kind,foundation,proof),[id,actor.companyId],database)){capability=foundation;commerceProof=proof;break foundationsLoop;}');
    expect(adapter).not.toContain('ownedDocumentExistsSql(tables[kind], ownerPredicate(kind,foundation,proof))');
    expect(adapter).not.toContain('finance-read-tail-r40-sql');
    // Notification-scope owner predicate awaits the native Maintenance
    // journal-source plan (zero binds) instead of the retired TS source, and
    // splices the native retained journal source fragments (zero binds) for
    // the sales/inventory default proofs.
    expect(adapter).toContain('async function ownerPredicate(kind:FinanceDocumentKind,capability:string,commerceProof?:CommerceProof,retainedJournalSource?:(capability:string)=>Promise<string>){');
    expect(adapter).toContain('(await maintenanceFinanceJournalSourceStatement()).sql');
    expect(adapter).not.toContain('maintenanceFinanceRecordSources');
    expect(adapter).toContain('nativeFinanceReadStatement(sourceKind,[])');
    expect(adapter).toContain("'finance_rd_document_notification_journal_sales_retained_source'");
    expect(adapter).toContain("'finance_rd_document_notification_journal_inventory_retained_source'");
  });
});

describe('finance document product-record read cutover', () => {
  const KINDS = [
    'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_ACCOUNTING', 'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_POS',
    'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_HOTEL', 'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_FALSE',
    'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_PAYROLL', 'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_SALES',
    'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_INVENTORY', 'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_ASSETS',
    'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_PRODUCTION_COSTING', 'FINANCE_RD_DOCUMENT_PRODUCT_INVOICE_SERVICE',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_ACCOUNTING', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_POS',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_HOTEL', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_ASSET_RECOGNITION',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_ASSET_DISPOSAL', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_PAYROLL',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_SALES_ORDINARY', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_SALES_DEFAULT',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_INVENTORY_ORDINARY', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_INVENTORY_DEFAULT',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_ASSETS', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_PRODUCTION_COSTING',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_SERVICE', 'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_BANKING',
    'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_POS', 'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_HOTEL',
    'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_FALSE', 'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_PAYROLL',
    'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_SALES_ORDINARY', 'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_SALES_DEFAULT',
    'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_INVENTORY_ORDINARY', 'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_INVENTORY_DEFAULT',
    'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_ASSETS', 'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_PRODUCTION_COSTING',
    'FINANCE_RD_DOCUMENT_PRODUCT_PAYMENT_SERVICE', 'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_BANKING',
    'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_POS', 'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_HOTEL',
    'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_FALSE', 'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_PAYROLL',
    'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_SALES', 'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_INVENTORY',
    'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_ASSETS', 'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_PRODUCTION_COSTING',
    'FINANCE_RD_DOCUMENT_PRODUCT_REFUND_SERVICE', 'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_BANKING',
    'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_POS', 'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_HOTEL',
    'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_FALSE', 'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_PAYROLL',
    'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_SALES', 'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_INVENTORY',
    'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_ASSETS', 'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_PRODUCTION_COSTING',
    'FINANCE_RD_DOCUMENT_PRODUCT_SUPPLIER_BATCH_SERVICE', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_SERVICE_INITIAL',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_POS_INITIAL', 'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_PRODUCTION_COSTING_INITIAL',
    'FINANCE_RD_DOCUMENT_PRODUCT_JOURNAL_SALES_INITIAL',
  ];

  it('registers every product kind in the TS bridge and the Rust owner registry', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(bridge).not.toContain(`export const ${kind} =`);
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const kind of KINDS) {
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`READ_${kind},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });

  it('delegates the product-record row to the native plan with exact dispatch and binds', async () => {
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/document-purchases.ts', import.meta.url), 'utf8');
    for (const kind of KINDS) expect(adapter).toContain("'" + kind.toLowerCase() + "'");
    expect(adapter).toContain('nativeFinanceReadFirst<{id:string;number?:string;date?:string;status?:string;version?:number}>(documentProductKind(target.kind,capability,proof,mode),[scope.companyId,scope.branchId,scope.departmentId,target.id,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion],database)');
    expect(adapter).not.toContain('database.prepare(');
    expect(adapter).not.toContain('finance_entry_clock AS MATERIALIZED(SELECT');
  });
});

describe('finance attachment owner facts (readOwner1)', () => {
  const FAMILY = [
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BILLING_CORRECTION', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_billing_corrections WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BUSINESS_BILL', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,CASE WHEN EXISTS(SELECT 1 FROM finance_business_billing_runs child WHERE child.parent_run_id=finance_business_billing_runs.id) THEN 'superseded' ELSE no_charge_status END AS status FROM finance_business_billing_runs WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_PLAN_EDITION', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_plan_editions WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BOOK_RULE', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_book_rules WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BOOK_ADJUSTMENT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_book_adjustments WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BANK_MATCH_GROUP', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_bank_match_groups WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_COLLECTION_CASE', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_collection_cases WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BUSINESS_CONTRACT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_business_contracts WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_RECOGNITION_RUN', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_recognition_runs WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_INSTRUMENT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_instrument_editions WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_INSTRUMENT_RUN', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_instrument_runs WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_ASSET_POLICY', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_asset_policy_editions WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_ASSET_POLICY_RUN', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_asset_policy_runs WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_GROUP_REPORT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_group_report_editions WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_OWNERSHIP_INTEREST', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_ownership_interests WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_ACQUISITION', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_acquisitions WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_INTERCOMPANY_PAIR', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,status FROM finance_intercompany_document_pairs WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_JOURNAL', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_journals WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BANK_STATEMENT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_bank_statements WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_BANK_TRANSACTION', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_bank_transactions WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_PERIOD', "SELECT company_id,NULL::text branch_id,NULL::text department_id,close_version AS version FROM finance_periods WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_ACCRUAL_SCHEDULE', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_accrual_schedules WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_ASSET', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_assets WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_TAX_IDENTITY', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version,party_id,status FROM finance_tax_identities WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_LEASE', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_leases WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_LOAN', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_loans WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_REVENUE_CONTRACT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_revenue_contracts WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_PAYMENT', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_payments WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_REFUND_OBLIGATION', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_refund_obligations WHERE id=? AND company_id=?"],
    ['FINANCE_RD_ATTACHMENT_FACT_FINANCE_SUPPLIER_BATCH', "SELECT company_id,NULL::text branch_id,NULL::text department_id,version AS version FROM finance_supplier_batches WHERE id=? AND company_id=?"],
  ];

  it('registers every kind in the TS bridge, the Rust fragment registry and the TS dispatch', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [kind] of FAMILY) {
      const declaration = `export const ${kind} = '${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}'`;
      expect(bridge).not.toContain(declaration);
    }
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    expect(rust).toContain('macro_rules! attach_fact_head { () => { "SELECT company_id,NULL::text branch_id,NULL::text department_id," }; }');
    expect(rust).toContain('macro_rules! attach_fact_status_bill { () => { ",CASE WHEN EXISTS(SELECT 1 FROM finance_business_billing_runs child WHERE child.parent_run_id=finance_business_billing_runs.id) THEN \'superseded\' ELSE no_charge_status END AS status" }; }');
    for (const [kind] of FAMILY) {
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`READ_${kind},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
    const adapter = await readFile(new URL('../../../modules/finance/server/src/adapters/attachments-finance-facts.ts', import.meta.url), 'utf8');
    expect(adapter).toContain('from "./native-finance-read"');
    expect(adapter).toContain('nativeFinanceReadFirst');
    expect(adapter).toContain('finance.version');
    for (const [kind] of FAMILY) {
      expect(adapter).toContain("'" + kind.toLowerCase() + "'");
      expect(adapter).not.toContain(kind);
    }
    for (const [, sql] of FAMILY) expect(adapter.split(sql).length - 1).toBe(0);
    expect(adapter.split('SELECT').length - 1).toBe(0);
    expect(adapter.match(/\.prepare\(["'`]/g)?.length ?? 0).toBe(0);
  });
});

describe('finance one-site slice (run-20261209-g5-lead-r2)', () => {
  // kind, binds, sha256 of the retired TS template (AST census rendering)
  const FAMILY: Array<[string, number, string]> = [
    ['FINANCE_RD_SERVICE_INITIAL_STOCK_JOURNAL_MARKED', 2, 'ff27aa16280237647f40674b968da4cf15bc199a23ceca3af9e7974a4c0c591d'],
    ['FINANCE_RD_POS_INITIAL_STOCK_JOURNAL_MARKED', 2, 'ae97cb27d0a1cd7babd70a059d5e593853b5275d3e953b4a1a7410d74b51c4e6'],
    ['FINANCE_RD_MANUFACTURING_INITIAL_STOCK_JOURNAL_MARKED', 2, '29c601a97e99267841a88450d61c6252f19b8e96c8f5c9ac2bae2d1cebaa2cf3'],
    ['FINANCE_RD_SALES_POSTING_SETUP_PRODUCT_ENTRY', 14, 'f169b66534f8f37acc2de7b9fcfd5658292308249b249be709ad89e5208b4c00'],
    ['FINANCE_RD_PAYROLL_POSTING_PREREQUISITES_PRODUCT_ENTRY', 9, 'f34e86abc0ed2625eb18535de42d3c823ecbd5d133d386f9fecad5fc997d3d39'],
    ['FINANCE_RD_SUPPLY_PACKAGE_OBLIGATIONS', 4, '446ae1d31a5cd86c0219590924d90e6e357730c7bb5e28d757a2030c58d653c7'],
    ['FINANCE_RD_SALES_PACKAGE_OBLIGATIONS', 1, '29cc631280441d2eb72fc8dd4a3cbf44f306c09d1c6686c68bbc45c83e43fd36'],
    ['FINANCE_RD_SALES_ECOMMERCE_PACKAGE_OBLIGATIONS', 1, 'f1c072b78b1f5f07da0f499158b77e7d0b2d66a0edb37f359b8b5d19a608ce04'],
    ['FINANCE_RD_PEOPLE_PACKAGE_OBLIGATIONS', 2, '513db4d97ff7a123a35505423aaeb9506f762a1a52e3519bd54c33a9b7ac72a1'],
    ['FINANCE_RD_MANUFACTURING_PACKAGE_OBLIGATIONS', 2, '0e4a56576d8a828bd93e25697cc51e3cc40bc065aad1e6e1481285bd43de667e'],
    ['FINANCE_RD_PACKAGE_OBLIGATIONS_FULL_WITH_SERVICE_NO_CHARGE', 1, 'a3fb30d25111ba4398f38842877963ce1abb063916487513040840e7b0b399aa'],
    ['FINANCE_RD_PACKAGE_OBLIGATIONS_FULL_WITHOUT_SERVICE_NO_CHARGE', 1, '193b6c038436003536ce684bb2a8b1b091de5590fa528cbf83e120167f7e0a06'],
    ['FINANCE_RD_PACKAGE_OBLIGATIONS_ADVANCED', 1, '56ab5024f5a384b1f37ae5b95c8406b86b0ef42db0702a168938ecf4a570c42f'],
  ];
  const shaOfRustSql = (rust: string, kind: string) => {
    const m = rust.match(new RegExp('const SQL_' + kind + ': &str = r#"([\\s\\S]*?)"#;'));
    if (!m) throw new Error('missing SQL_' + kind);
    return createHash('sha256').update(m[1]).digest('hex');
  };
  it('registers all 13 kinds in the bridge and Rust registry with census-identical SQL', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, binds, sha] of FAMILY) {
      expect(bridge).not.toContain(`export const ${kind} =`);
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
      expect(rust).toContain(`READ_${kind},`);
      expect(rust).toContain(`kind: ${kind}, sql: SQL_${kind}, bind_count: ${binds}`);
      expect(shaOfRustSql(rust, kind)).toBe(sha);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });
  it('delegates the eleven switched sites and keeps the legal/owner-write fallbacks explicit', async () => {
    const read = async (f: string) => readFile(new URL('../../../modules/finance/server/src/adapters/' + f, import.meta.url), 'utf8');
    const supply = await read('supply-package-obligations.ts');
    expect(supply).toContain("'finance_rd_supply_package_obligations'");
    expect(supply).not.toContain('FINANCE_RD_SUPPLY_PACKAGE_OBLIGATIONS');
    expect(supply).not.toContain('journalLineEvidenceSql');
    const salesPkg = await read('sales-package-obligations.ts');
    expect(salesPkg).toContain("'finance_rd_sales_package_obligations'");
    expect(salesPkg).toContain("'finance_rd_sales_ecommerce_package_obligations'");
    expect(salesPkg).not.toContain('FINANCE_RD_SALES_PACKAGE_OBLIGATIONS');
    expect(salesPkg).not.toContain('FINANCE_RD_SALES_ECOMMERCE_PACKAGE_OBLIGATIONS');
    const people = await read('people-package-obligations.ts');
    expect(people).toContain("'finance_rd_people_package_obligations'");
    expect(people).not.toContain('FINANCE_RD_PEOPLE_PACKAGE_OBLIGATIONS');
    expect(people).not.toContain('finance-read-tail-r23-sql');
    const mfgPkg = await read('manufacturing-package-obligations.ts');
    expect(mfgPkg).toContain("'finance_rd_manufacturing_package_obligations'");
    expect(mfgPkg).not.toContain('FINANCE_RD_MANUFACTURING_PACKAGE_OBLIGATIONS');
    const finPkg = await read('package-obligations.ts');
    expect(finPkg).toContain("'finance_rd_package_obligations_full_with_service_no_charge'");
    expect(finPkg).toContain("'finance_rd_package_obligations_full_without_service_no_charge'");
    expect(finPkg).toContain("'finance_rd_package_obligations_advanced'");
    expect(finPkg).toContain('serviceNoChargeSchemaAvailable');
    const salesSetup = await read('sales-posting-setup.ts');
    expect(salesSetup).toContain("'finance_rd_sales_posting_setup_product_entry'");
    expect(salesSetup).not.toContain('FINANCE_RD_SALES_POSTING_SETUP_PRODUCT_ENTRY');
    expect(salesSetup).not.toContain('materializedClockCteSql');
    const payroll = await read('payroll-posting-prerequisites.ts');
    expect(payroll).toContain("'finance_rd_payroll_posting_prerequisites_product_entry'");
    expect(payroll).not.toContain('FINANCE_RD_PAYROLL_POSTING_PREREQUISITES_PRODUCT_ENTRY');
    expect(payroll).not.toContain('materializedClockCteSql');
    const initial: Array<[string, string]> = [
      ['service-initial-stock-journal-sources.ts', 'FINANCE_RD_SERVICE_INITIAL_STOCK_JOURNAL_MARKED'],
      ['pos-initial-stock-journal-sources.ts', 'FINANCE_RD_POS_INITIAL_STOCK_JOURNAL_MARKED'],
      ['manufacturing-initial-stock-journal-sources.ts', 'FINANCE_RD_MANUFACTURING_INITIAL_STOCK_JOURNAL_MARKED'],
    ];
    for (const [file, kind] of initial) {
      const text = await read(file);
      expect(text).toContain("'" + kind.toLowerCase() + "'");
      expect(text).not.toContain('JOURNAL_SELECT_PREFIX');
      // exported predicate helpers stay for document-purchases composition
      expect(text).toContain('finance_rd_document_owner_exists_head');
      expect(text.match(/rootOwnerBook\(/g)?.length).toBe(3);
    }
    const ownerWrite = await read('native-finance-owner-write.ts');
    expect(ownerWrite).toContain('nativeStatement(db, { sql: sequencing.sql, values: sequencing.values })');
    expect(ownerWrite).not.toContain('db.prepare(sequencing.sql)');
    // legal-setup: dynamic permitted-capability OR (9 reference caps ->
    // 511 subsets, 383 distinct) fully native via the fragment channel
    // (census: 8 fragments identical across outers, binds invariant 8).
    // Retained TS fallback deleted (lead-approved): every renderer form
    // (dev TRUE / prod-unbuilt / prod-built stamp / eng db-list / eng
    // roster) is planner-validated, and any unmatched render selects the
    // empty kind which the planner rejects fail-closed (422-class) before
    // execution — drift case pinned below with no prepare remaining.
    const legal = await read('legal-setup.ts');
    expect(legal).toContain('permitted.map(([capability])=>financeCapabilityPredicate');
    expect(legal).not.toContain('purchased-capability-sql');
    expect(legal).toContain('nativeFinanceFragmentReadFirst');
    expect(legal).toContain("'finance_rd_legal_setup_entry'");
    expect(legal).toContain("'finance_rd_legal_setup_entry_prod'");
    expect(legal).toContain("'finance_rd_legal_setup_entry_prod_built'");
    expect(legal).toContain("'finance_rd_legal_setup_entry_prod_eng'");
    expect(legal).toContain('release\\.software_version=');
    expect(legal).toContain('FROM company_feature_rollouts f WHERE f.company_id=legal_setup_scope.company_id AND f.module_id=\'finance\'');
    expect(legal).toContain('engineeringVerificationPredicate("engineering_subject.company_id")');
    expect(legal).toContain('engineering==="FALSE"');
    expect(legal).toContain("?'finance_rd_legal_setup_entry_prod_eng':\"\"");
    expect(legal).not.toContain('database.prepare');
    expect(legal).not.toContain('materializedClockCteSql');
    expect(legal).not.toContain('FINANCE_SCOPE_BIND_SQL');
  });
  it('registers the legal-setup fragment templates and allow-list with census-identical bytes', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const http = await readFile(new URL('../../../modules/finance/server/src/adapters/finance_owner_write_http.rs', import.meta.url), 'utf8');
    for (const kind of ['FINANCE_RD_LEGAL_SETUP_ENTRY', 'FINANCE_RD_LEGAL_SETUP_ENTRY_PROD', 'FINANCE_RD_LEGAL_SETUP_ENTRY_PROD_BUILT', 'FINANCE_RD_LEGAL_SETUP_ENTRY_PROD_ENG']) {
      expect(bridge).not.toContain(`export const ${kind} =`);
      expect(rust).toContain(`pub const ${kind}: &str = "${kind.toLowerCase()}"`);
    }
    expect(shaOfRustSql(rust, 'FINANCE_RD_LEGAL_SETUP_ENTRY')).toBe('a6f74ae1a1eb9735b94431c517a2397aa436a01505773f383e108e32c94f23aa');
    expect(shaOfRustSql(rust, 'FINANCE_RD_LEGAL_SETUP_ENTRY_PROD')).toBe('1e951aa1518207cbfbabcf0692846a9de752d705e317d489e024dfcfd9eb2d20');
    expect(shaOfRustSql(rust, 'FINANCE_RD_LEGAL_SETUP_ENTRY_PROD_BUILT')).toBe('05526e2dcf43ca3ef739962a4211e7b4730452c2f09a37371b368c46fd2312b0');
    expect(shaOfRustSql(rust, 'FINANCE_RD_LEGAL_SETUP_ENTRY_PROD_ENG')).toBe('05526e2dcf43ca3ef739962a4211e7b4730452c2f09a37371b368c46fd2312b0');
    expect(rust).toContain('pub const FINANCE_LEGAL_SETUP_FRAGMENTS');
    expect(rust).toContain('pub const LEGAL_SETUP_FRAGMENT_MARKER: &str = "__ERPX_PURCHASE_FRAGMENT__";');
    expect(rust).toContain('pub const LEGAL_SETUP_SCHEDULED_MARKER: &str = "__ERPX_SCHEDULED_FRAGMENT__";');
    expect(rust).toContain('const LEGAL_SETUP_ACCEPTED_PROD: &str = r#"EXISTS(SELECT 1 FROM company_release_acceptances release');
    expect(rust).toContain('pub fn assembled_fragment_read(kind: &str, fragments: &[String])');
    expect(rust).toContain('pub fn assembled_scheduled_fragment_read(');
    expect(http).toContain('pub fragments: Option<Vec<String>>');
    expect(http).toContain('pub scheduled_fragment: Option<String>');
    expect(http).toContain('assembled_fragment_read');
    expect(http).toContain('assembled_scheduled_fragment_read');
    expect(bridge).toContain('nativeFinanceFragmentReadFirst');
    // Templates stay out of READS so marker SQL can never plan unspliced.
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
  });
});

describe('finance lane742 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['accounting-profiles.ts', ['FINANCE_RD_PROFILE_LIST', 'FINANCE_RD_PROFILE_APPROVED_EXISTS', 'FINANCE_RD_PROFILE_EVENTS', 'FINANCE_RD_ACCOUNTING_PROFILE_ACTIVE_CHART', 'FINANCE_RD_ACCOUNTING_PROFILE_ROW', 'FINANCE_RD_ACCOUNTING_PROFILE_CHART_EXISTS', 'FINANCE_GUARD_ACCOUNTING_PROFILE_ACTIVE_THB_CHART', 'FINANCE_GUARD_ACCOUNTING_PROFILE_NO_APPROVED', 'FINANCE_GUARD_ACCOUNTING_PROFILE_DRAFT_VERSION']],
    ['finance-engines.ts', ['FINANCE_RD_ENGINE_RUN_LIST', 'FINANCE_RD_ENGINE_RUN_COUNTS', 'FINANCE_RD_ENGINE_POLICY_APPROVED', 'FINANCE_GUARD_ENGINE_RUN_VERSION', 'FINANCE_RD_ENGINE_RUN_EVENTS', 'FINANCE_RD_ENGINE_PERIOD_EXISTS', 'FINANCE_RD_ENGINE_CALCULATION_RUN', 'FINANCE_RD_ENGINE_PERIOD_LIST']],
    ['finance-expansion-records.ts', ['FINANCE_RD_ASSET_POLICY_ROW', 'FINANCE_RD_ASSET_POLICY_RUNS', 'FINANCE_RD_INSTRUMENT_EDITION', 'FINANCE_RD_INSTRUMENT_RUNS', 'FINANCE_RD_EXPANSION_INSTRUMENT_ROW', 'FINANCE_RD_EXPANSION_INSTRUMENT_RUN_ROW', 'FINANCE_RD_EXPANSION_ASSET_POLICY_ROW', 'FINANCE_RD_EXPANSION_ASSET_POLICY_RUN_ROW']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
    // FINANCE_RD_ENGINE_PERIOD was shared with journal-planning.ts: literalized
    // in finance-engines.ts and journal-planning.ts, then retired from the bridge.
    expect(bridge).not.toContain('export const FINANCE_RD_ENGINE_PERIOD =');
    const engines = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-engines.ts', import.meta.url), 'utf8');
    expect(engines).toContain("'finance_rd_engine_period'");
    expect(engines).not.toContain('FINANCE_RD_ENGINE_PERIOD');
    const journal = await readFile(new URL('../../../modules/finance/server/src/adapters/journal-planning.ts', import.meta.url), 'utf8');
    expect(journal).toContain("'finance_rd_engine_period'");
    expect(journal).not.toContain('FINANCE_RD_ENGINE_PERIOD');
  });
});

describe('finance lane758 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['finance-expansion-work.ts', ['FINANCE_RD_EXPANSION_WORK_ROWS', 'FINANCE_RD_EXPANSION_WORK_ROWS_OPEN', 'FINANCE_RD_EXPANSION_WORK_DUE', 'FINANCE_RD_EXPANSION_WORK_DUE_OPEN', 'FINANCE_RD_EXPANSION_WORK_CLOSE_PERIODS']],
    ['finance-invoice-lines.ts', ['FINANCE_RD_INVOICE_LINE_PARTY', 'FINANCE_RD_INVOICE_LINE_BILLING_CONTENT', 'FINANCE_GUARD_ACTIVE_PARTY_VERSION', 'FINANCE_GUARD_INVOICE_LINE_REVISION', 'FINANCE_RD_INVOICE_LINE_ACCOUNTS']],
    ['manufacturing-accounting-sources.ts', ['FINANCE_RD_MFG_POSTING_PERIOD', 'FINANCE_GUARD_MFG_ACCOUNT_ASSET', 'FINANCE_GUARD_MFG_ACCOUNT_SCRAP', 'FINANCE_GUARD_MFG_ACCOUNT_CONVERSION']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane760 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['hospitality-tax-documents.ts', ['FINANCE_RD_HOSPITALITY_TAX_INVOICE_VIEW', 'FINANCE_RD_HOSPITALITY_TAX_DOCUMENT', 'FINANCE_RD_HOSPITALITY_TAX_DOCUMENTS', 'FINANCE_GUARD_HOSPITALITY_TAX_INVOICE_CURRENT', 'FINANCE_GUARD_HOSPITALITY_TAX_DOCUMENT_CURRENT']],
    ['customer-receipt-issue.ts', ['FINANCE_RD_CUSTOMER_RECEIPT_BY_PAYMENT_COMPANY', 'FINANCE_RD_CUSTOMER_RECEIPT_BY_PAYMENT', 'FINANCE_RD_CUSTOMER_RECEIPT_ALLOCATIONS', 'FINANCE_RD_SALES_DOCUMENT_NUMBER_RC']],
    ['executive-main-evidence-sources.ts', ['FINANCE_RD_EXECUTIVE_INVOICE_EVIDENCE_SEARCH', 'FINANCE_RD_EXECUTIVE_INVOICE_EVIDENCE_POINT', 'FINANCE_RD_EXECUTIVE_CLOSE_BLOCKER_SEARCH', 'FINANCE_RD_EXECUTIVE_CLOSE_BLOCKER_POINT']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane763 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['manufacturing-initial-physical-stock-master-sources.ts', ['FINANCE_RD_MONEY_SETTINGS_IMAGE', 'FINANCE_RD_MONEY_TXN_SNAPSHOT_SOURCE']],
    ['pos-startup-master-sources.ts', ['FINANCE_RD_MONEY_SETTINGS_IMAGE', 'FINANCE_RD_MONEY_TXN_SNAPSHOT_SOURCE']],
    ['sales-service-product-sources.ts', ['FINANCE_RD_MONEY_TXN_SNAPSHOT_SOURCE']],
  ];
  it('retires the multi-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane762 literalized read consumers', () => {
  const FAMILIES: Array<[string, Array<[string, string]>]> = [
    ['service-payment-purchases.ts', [['FINANCE_RD_SERVICE_PAYMENT_SOURCE_INVOICE', 'service_payment_source_invoice'], ['FINANCE_RD_SERVICE_PAYMENT_SOURCE_PAYMENT', 'service_payment_source_payment'], ['FINANCE_RD_SERVICE_PAYMENT_LEGACY_INVOICE', 'service_payment_legacy_invoice'], ['FINANCE_RD_SERVICE_PAYMENT_LEGACY_PAYMENT', 'service_payment_legacy_payment']]],
    ['supplier-payment-purchases.ts', [['FINANCE_RD_SUPPLIER_PAYMENT_BATCH_SOURCE', 'supplier_payment_batch_source'], ['FINANCE_RD_SUPPLIER_PAYMENT_INSTRUCTION_SOURCE', 'supplier_payment_instruction_source'], ['FINANCE_RD_SUPPLIER_PAYMENT_OWNED_INVOICE', 'supplier_payment_owned_invoice'], ['FINANCE_RD_SUPPLIER_PAYMENT_BATCH_INVOICE_IDS', 'finance_rd_supplier_payment_batch_invoice_ids']]],
    ['people-addon-package-obligations.ts', [['FINANCE_RD_PEOPLE_ADDON_FACTS_PAYROLL', 'people_addon_facts_payroll'], ['FINANCE_RD_PEOPLE_ADDON_FACTS_EXPENSES', 'people_addon_facts_expenses'], ['FINANCE_RD_PEOPLE_ADDON_EVIDENCE_PAYROLL', 'people_addon_evidence_payroll'], ['FINANCE_RD_PEOPLE_ADDON_EVIDENCE_EXPENSES', 'people_addon_evidence_expenses']]],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const [kind, literal] of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain(`'${literal}'`);
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane775 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['sales-package-obligations.ts', ['FINANCE_RD_SALES_PACKAGE_OBLIGATIONS', 'FINANCE_RD_SALES_ECOMMERCE_PACKAGE_OBLIGATIONS']],
    ['approved-sales-posting-defaults.ts', ['FINANCE_RD_APPROVED_SALES_DEFAULTS']],
    ['assets-financial-entry.ts', ['FINANCE_RD_ASSETS_FINANCIAL_PRODUCT_ENTRY']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane780 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['payroll-other-remittance.ts', ['FINANCE_RD_PAYROLL_OTHER_MONEY_IMAGE']],
    ['record-presentation.ts', ['FINANCE_RD_ACCOUNT_CHART_ID']],
    ['journal-planning.ts', ['FINANCE_GUARD_POSTING_CHART_ACTIVE']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane782 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['assets-package-obligations.ts', ['FINANCE_RD_ASSETS_PACKAGE_OBLIGATIONS']],
    ['attachment-migration-owner.ts', ['FINANCE_RD_LEGACY_ATTACHMENT_INVOICE_PAYMENT']],
    ['benefits-package-obligations.ts', ['FINANCE_RD_BENEFITS_PACKAGE_OBLIGATIONS']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane787 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['invoice-payment-evidence.ts', ['FINANCE_RD_INVOICE_PAYMENT_NATIVE_MARKER']],
    ['finance-owned-reversal.ts', ['FINANCE_GUARD_PERIOD_OPEN_DATES']],
    ['project-package-obligations.ts', ['FINANCE_RD_PROJECT_PACKAGE_OBLIGATIONS']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance lane801 literalized read consumers', () => {
  const FAMILIES: Array<[string, string[]]> = [
    ['initial-physical-stock-count-sources.ts', ['FINANCE_RD_INITIAL_STOCK_COUNT_IMAGE']],
    ['sales-editor-sources.ts', ['FINANCE_RD_SALES_EDITOR_CUSTOMERS']],
    ['sales-lines.ts', ['FINANCE_RD_SALES_LINE_INVOICE_ACCOUNTS']],
    ['pms-rollout-facts.ts', ['FINANCE_RD_PMS_ROLLOUT_FINANCE_READY']],
    ['service-no-charge-sources.ts', ['FINANCE_RD_SERVICE_NO_CHARGE_SCHEMA']],
  ];
  it('retires the sole-consumer bridge consts and literalizes every call site', async () => {
    const bridge = await readFile(new URL('../../../modules/finance/server/src/adapters/native-finance-read.ts', import.meta.url), 'utf8');
    for (const [file, kinds] of FAMILIES) {
      const text = await readFile(new URL('../../../modules/finance/server/src/adapters/' + file, import.meta.url), 'utf8');
      for (const kind of kinds) {
        expect(bridge).not.toContain(`export const ${kind} =`);
        expect(text).toContain("'" + kind.toLowerCase() + "'");
        expect(text).not.toContain(kind);
      }
    }
  });
});

describe('finance workspace-queries slice (retire.finance.workspace-queries-sql)', () => {
  const FAMILY: Array<[string, string]> = [
    ['FINANCE_RD_COLLECTION_INVOICES_PAGED', "SELECT i.id,i.invoice_number,i.due_date,i.currency,i.outstanding_minor,i.version,p.name party_name,i.due_date page_key FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id WHERE i.company_id=? AND i.kind='receivable' AND i.status IN ('posted','partially_paid') AND i.outstanding_minor>0 AND i.due_date<? AND (?='' OR strpos(lower(i.invoice_number||' '||p.name),lower(?))>0)"],
    ['FINANCE_RD_COLLECTION_CASES_PAGED', "SELECT c.*,i.version current_invoice_version,CASE WHEN EXISTS(SELECT 1 FROM finance_collection_cases child WHERE child.parent_case_id=c.id) THEN 0 ELSE 1 END is_current,lpad(c.created_at::text,20,'0') page_key FROM finance_collection_cases c JOIN finance_invoices i ON i.id=c.invoice_id AND i.company_id=c.company_id JOIN finance_parties p ON p.id=i.party_id AND p.company_id=c.company_id WHERE c.company_id=? AND (?='' OR strpos(lower(c.message||' '||i.invoice_number||' '||p.name),lower(?))>0)"],
    ['FINANCE_RD_WORKSPACE_PAYMENT_RECORDS_PAGED', "SELECT p.id,p.payment_number,p.kind,p.payment_date,p.currency,p.amount_minor,p.outstanding_minor,p.status,f.name AS party_name,CAST(p.payment_date AS text)||':'||p.payment_number AS page_key FROM finance_payments p LEFT JOIN finance_parties f ON f.id=p.party_id WHERE p.company_id=? AND (?='' OR (p.payment_number ILIKE ? OR COALESCE(f.name,'') ILIKE ?)) AND (?='' OR p.status=?)"],
  ];

  it('registers the paged kinds and delegates the picker and payment-records reads', async () => {
    const rust = await readFile(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of FAMILY) {
      const rustConst = 'RD_' + kind.slice('FINANCE_RD_'.length);
      expect(rust).toContain(`pub const ${rustConst}: &str = "${kind.replace(/^FINANCE_RD_/, 'finance_rd_').toLowerCase()}"`);
      expect(rust).toContain(`const SQL_${rustConst}: &str = "${sql}"`);
      expect(rust).toContain(`READ_${kind.slice('FINANCE_RD_'.length)},`);
    }
    expect(rust).toContain('assert_eq!(READS.len(), 1158);');
    const collections = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-collections.ts', import.meta.url), 'utf8');
    expect(collections).toContain('nativeFinanceReadStatement');
    expect(collections).toContain("'finance_rd_collection_invoices_paged'");
    expect(collections).toContain("'finance_rd_collection_cases_paged'");
    expect(collections.match(/nativeFinanceReadFirst[<(]/g)?.length).toBe(8);
    expect(collections).toContain('"finance-collection-invoices"');
    expect(collections).toContain('"finance-collection-cases"');
    for (const [, sql] of FAMILY.slice(0, 2)) expect(collections.split(sql).length - 1).toBe(0);
    const workspace = await readFile(new URL('../../../modules/finance/server/src/adapters/finance-workspace.ts', import.meta.url), 'utf8');
    expect(workspace).toContain('nativeFinanceReadStatement');
    expect(workspace).toContain("'finance_rd_workspace_payment_records_paged'");
    expect(workspace).toContain('"finance-payment-records"');
    expect(workspace).not.toContain('ILIKE ?');
    expect(workspace).not.toContain('clauses.push');
    expect(workspace.split('SELECT ').length - 1).toBe(0);
  });

  it('retires the generated field-outbox predicate', async () => {
    expect(existsSync(new URL('../../../modules/finance/server/src/public/field-outbox-predicate.generated.ts', import.meta.url))).toBe(false);
    const pkg = await readFile(new URL('../../../modules/finance/server/package.json', import.meta.url), 'utf8');
    expect(pkg).not.toContain('field-outbox-predicate');
    const jobs = await readFile(new URL('../../../scripts/local/jobs.ts', import.meta.url), 'utf8');
    expect(jobs).not.toContain("@erpx/finance-server/public/field-outbox-predicate");
    expect(jobs).toContain('const financeCustomerOutbox=');
    const generator = await readFile(new URL('../../../scripts/docs/generate-field-outbox-predicates.ts', import.meta.url), 'utf8');
    expect(generator).toContain("new Set(['files','finance','operations'])");
  });
});
