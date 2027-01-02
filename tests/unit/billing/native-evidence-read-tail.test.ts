import { access, readFile } from 'node:fs/promises';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The retired owner-local evidence reader builds no SQL of its own. Mock the
// native owner port and assert the exact typed kind and positional values it
// sends; the caller's pool must never receive a TypeScript-authored SELECT.
const ownerQuery = vi.hoisted(() => vi.fn(async (_client: unknown, _kind: string, _values: unknown[]) => ({ rows: [] } as never)));
const ownerBind = vi.hoisted(() => vi.fn(async (_db: unknown, _kind: string, _values: readonly unknown[]) => ({ bind: vi.fn(), first: vi.fn(async () => ({})) })));
vi.mock('../../../modules/billing/server/src/adapters/native-billing-owner-write', () => ({
  nativeBillingOwnerQuery: ownerQuery,
  nativeBillingOwnerBind: ownerBind,
}));
vi.mock('../../../modules/commercial/server/src/adapters/native-owner-read', () => ({
  nativeCommercialOwnerRead: vi.fn(async () => 'SELECT 1 FROM billing_usage_snapshots'),
  COMMERCIAL_RD_USAGE_METER: 'usage.meter',
  COMMERCIAL_RD_USAGE_SNAPSHOT: 'usage.snapshot',
}));
const { nativeBillingEvidenceDownload, nativeBillingEvidenceUpload } = await import('@erpx/billing-server/public/native-billing-evidence-page');
const { billingLink, applyLegacyStripeEvent } = await import('@erpx/billing-server/adapters/beta-billing');

// The adapter repositories are file-local (their only consumers are the
// entrypoints in the same file), so their typed-kind mappings are pinned at
// source level: exact TS mapping text, no exported repository, no local
// SELECT-side query call, and the same kind constant in the Rust owner.
const billingSrcRoot = new URL('../../../modules/billing/server/src/', import.meta.url);
const billingTs = (p: string) => readFile(new URL(p, billingSrcRoot), 'utf8');
const rsOwnerKinds = () => billingTs('domain/billing_owner_write.rs');

describe('Billing owner-local evidence read tail', () => {
  it('has no TypeScript scan drain; the jobs sweep calls the native drain route per Holding', async () => {
    const application = await billingTs('application/evidence.ts');
    const adapter = await billingTs('adapters/billing-attachments.ts');
    for (const retired of ['drainBillingEvidenceScans', 'claimScan', 'scanSource', 'markScanning', 'completeScan', 'retryScan', 'scanAttachmentBytes']) {
      expect(application).not.toContain(retired);
    }
    expect(adapter).not.toContain('export const drainBillingEvidenceScans');
    expect(adapter).not.toContain("'scan_claim'");
    expect(adapter).toContain('nativeDrainBillingEvidenceScans');
    expect(adapter).toContain('/billing/evidence/scans/drain');
    const jobs = await readFile(new URL('../../../platform/runtime/server/src/adapters/runtime/jobs.ts', import.meta.url), 'utf8');
    expect(jobs).toContain("isolate('billing_evidence_scans_failed',");
    expect(jobs).toContain('nativeDrainBillingEvidenceScans(new Headers(),binding.slug,host)');
    // The sweep imports the native-route wrapper from the billing public
    // barrel; the retired TS drain itself stays deleted (asserted above).
    expect(jobs).toContain('const {nativeDrainBillingEvidenceScans}=await import("@erpx/billing-server/public/billing-attachments");');
  });

  it('has no TypeScript evidence repository chain; transfer is native-authoritative', async () => {
    const adapter = await billingTs('adapters/billing-api.ts');
    const application = await billingTs('application/api.ts');
    for (const retired of ['scopedEvidence', 'deniedUnavailable', 'deniedMissingFile', 'allowedEvidence', 'existingEvidence', 'billingAccountExists', 'retainQuarantine', 'nativeEvidenceAccessEvent', 'evidence_retain', 'evidence_scoped_read', 'evidence_existing_read']) {
      expect(adapter).not.toContain(retired);
      expect(application).not.toContain(retired);
    }
    expect(adapter).not.toContain('.query(');
    expect(adapter).toContain('nativeEvidenceUpload:(request,holdingSlug)=>nativeBillingEvidenceUpload(request,holdingSlug)');
    expect(adapter).toContain('nativeEvidenceDownload:(request,holdingSlug,evidenceId)=>nativeBillingEvidenceDownload(request,holdingSlug,evidenceId)');
    expect(application.split('NATIVE_BILLING_EVIDENCE_UNAVAILABLE').length - 1).toBe(2);
    expect(application).toContain('nativeEvidenceUpload?');
    expect(application).toContain('nativeEvidenceDownload?');
  });

  it('fails closed when native evidence configuration is missing or invalid', async () => {
    const previous = process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
    const upload = () => new Request('https://fixture.example/api', { method: 'POST', body: new Uint8Array([1, 2, 3]) });
    try {
      delete process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
      await expect(nativeBillingEvidenceDownload(new Request('https://fixture.example/api'), 'slug', 'source')).rejects.toMatchObject({ status: 503, code: 'NATIVE_BILLING_EVIDENCE_UNAVAILABLE' });
      await expect(nativeBillingEvidenceUpload(upload(), 'slug')).rejects.toMatchObject({ status: 503, code: 'NATIVE_BILLING_EVIDENCE_UNAVAILABLE' });
      process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG = 'not-json';
      await expect(nativeBillingEvidenceDownload(new Request('https://fixture.example/api'), 'slug', 'source')).rejects.toMatchObject({ status: 503, code: 'NATIVE_BILLING_EVIDENCE_CONFIGURATION_INVALID' });
      await expect(nativeBillingEvidenceUpload(upload(), 'slug')).rejects.toMatchObject({ status: 503, code: 'NATIVE_BILLING_EVIDENCE_CONFIGURATION_INVALID' });
    } finally {
      if (previous === undefined) delete process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
      else process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG = previous;
    }
  });

  it('maps native evidence failures and returns native upload and download replies', async () => {
    const previous = process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
    process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3456', timeoutMs: 1000 });
    const fetchMock = vi.fn(async (..._args: unknown[]) => Response.json({ error: { code: 'EVIDENCE_NOT_AVAILABLE', message: 'quarantined' } }, { status: 423 }));
    vi.stubGlobal('fetch', fetchMock);
    try {
      await expect(nativeBillingEvidenceDownload(new Request('https://fixture.example/api'), 'slug', 'source')).rejects.toMatchObject({ status: 423, code: 'EVIDENCE_NOT_AVAILABLE' });
      fetchMock.mockResolvedValueOnce(Response.json({ error: { code: 'NOT_FOUND', message: 'missing' } }, { status: 404 }));
      await expect(nativeBillingEvidenceDownload(new Request('https://fixture.example/api'), 'slug', 'source')).rejects.toMatchObject({ status: 404, code: 'NOT_FOUND' });
      fetchMock.mockResolvedValueOnce(Response.json({ error: { code: 'KEY_CONFLICT', message: 'used' } }, { status: 409 }));
      await expect(nativeBillingEvidenceUpload(new Request('https://fixture.example/api', { method: 'POST', body: new Uint8Array([1, 2, 3]) }), 'slug')).rejects.toMatchObject({ status: 409, code: 'KEY_CONFLICT' });
      fetchMock.mockResolvedValueOnce(new Response(new Uint8Array([1, 2, 3]), { headers: { 'content-type': 'application/pdf', 'content-disposition': "attachment; filename*=UTF-8''source.pdf" } }));
      const download = await nativeBillingEvidenceDownload(new Request('https://fixture.example/api'), 'slug', 'source');
      expect(download.bytes).toEqual(new Uint8Array([1, 2, 3]));
      expect(download.contentType).toBe('application/pdf');
      expect(download.contentDisposition).toContain('source.pdf');
      fetchMock.mockResolvedValueOnce(Response.json({ data: { id: 'hash', state: 'quarantined' } }, { status: 202 }));
      const uploadResult = await nativeBillingEvidenceUpload(new Request('https://fixture.example/api', { method: 'POST', body: new Uint8Array([1, 2, 3]) }), 'slug');
      expect(uploadResult).toEqual({ data: { id: 'hash', state: 'quarantined' }, status: 202 });
      expect(String(fetchMock.mock.calls.at(-1)?.[0])).toContain('/api/v1/holdings/slug/billing/evidence');
    } finally {
      vi.unstubAllGlobals();
      if (previous === undefined) delete process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG;
      else process.env.ERPX_NATIVE_BILLING_EVIDENCE_CONFIG = previous;
    }
  });
});

describe('Billing beta webhook read tail', () => {
  it('routes customer, inboxState and legacyCustomer through typed owner kinds with no local SQL', async () => {
    const prepare = vi.fn();
    const runtime = {
      CONTROL_DB: { prepare, batch: vi.fn(async () => ({})) },
      BETTER_AUTH_URL: 'https://fixture.example',
      STRIPE_SECRET_KEY: 'sk_test_fixture',
      STRIPE_WEBHOOK_SECRET: 'whsec_test',
    } as never;
    ownerBind.mockReset();
    ownerBind.mockImplementation(async (_db: unknown, kind: string, _values: readonly unknown[]) => ({
      bind: vi.fn(),
      first: vi.fn(async () =>
        kind === 'beta_customer'
          ? { customer_id: 'cus_1' }
          : kind === 'beta_inbox_state'
            ? { state: 'pending' }
            : { holding_id: 'h001' },
      ),
    }));
    vi.stubGlobal('fetch', vi.fn(async () => Response.json({ url: 'https://billing.stripe.com/b/session/test' })));
    try {
      await billingLink(runtime, 'h001', 'acme', 'owner@test', 'portal');
      await applyLegacyStripeEvent(
        runtime,
        {
          id: 'evt-1',
          type: 'customer.subscription.updated',
          created: 1,
          livemode: false,
          data: { object: { customer: 'cus_1' } },
        } as never,
        async () => ({ data: [] } as never),
      );
    } finally {
      vi.unstubAllGlobals();
    }
    expect(ownerBind).toHaveBeenCalledWith(expect.anything(), 'beta_customer', ['h001']);
    expect(ownerBind).toHaveBeenCalledWith(expect.anything(), 'beta_inbox_state', ['evt-1']);
    expect(ownerBind).toHaveBeenCalledWith(expect.anything(), 'beta_legacy_customer', ['cus_1']);
    expect(prepare).not.toHaveBeenCalled();
  });
});

describe('Billing target-rollout TypeScript chain retired', () => {
  it('has no TypeScript rollout files; readiness lives in the Rust owner', async () => {
    const base = new URL('../../../modules/billing/server/src/', import.meta.url);
    for (const p of ['application/target-rollout.ts', 'domain/target-rollout.ts', 'adapters/billing-target-rollout.ts', 'public/billing-target-rollout.ts'])
      await expect(access(new URL(p, base))).rejects.toThrow();
    expect(await readFile(new URL('adapters/target_rollout.rs', base), 'utf8')).toContain('PgTargetRolloutRepository');
  });
});

describe('Billing target read-tail native kinds', () => {
  it('reads the fixed target assignment, rating, invoice, consent, cost and extras rows by typed kinds', async () => {
    const ts = await billingTs('adapters/billing-target.ts');
    const rs = await rsOwnerKinds();
    expect(ts).not.toContain('export function nativeTargetBillingRepository');
    expect(ts).not.toContain('TargetMeasuredEvidence');
    expect(ts).not.toContain('TargetRatedLine');
    for (const [method, kind] of [
      ["operatingCosts:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_operating_costs',[value0,value1])", 'billing_rd_target_operating_costs'],
      ["assignment:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_assignment',[value0,value1])", 'billing_rd_target_assignment'],
      ["approvedRating:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_approved_rating',[value0,value1])", 'billing_rd_target_approved_rating'],
      ["approvedInvoice:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_target_approved_invoice',[value0])", 'billing_rd_target_approved_invoice'],
      ["rolloutEligibility:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_rollout_eligible',[value0,value1])", 'billing_rd_target_rollout_eligible'],
      ["legacyEnrollmentOverlap:(value0,value1,value2)=>nativeBillingOwnerQuery(c,'billing_rd_legacy_enrollment_overlap',[value0,value1,value2])", 'billing_rd_legacy_enrollment_overlap'],
      ["monthInvoices:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_month_invoice_exists',[value0,value1])", 'billing_rd_month_invoice_exists'],
      ["paymentConsent:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_target_payment_consent',[value0])", 'billing_rd_target_payment_consent'],
      ["providerCosts:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_provider_costs',[value0,value1])", 'billing_rd_target_provider_costs'],
      ["approvedExtras:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_approved_extras',[value0,value1])", 'billing_rd_target_approved_extras'],
    ] as const) {
      expect(ts).toContain(method);
      expect(rs).toContain(`"${kind}"`);
    }
    expect(ts).not.toContain('.query(');
  });
});

describe('Billing selected/assigned target price read tail', () => {
  it('reads selected and assigned prices by typed owner kinds with no local SQL', async () => {
    const ts = await billingTs('adapters/billing.ts');
    const targetTs = await billingTs('adapters/billing-target.ts');
    const rs = await rsOwnerKinds();
    expect(ts).not.toContain('export function nativeBillingRepository');
    // Retired from BillingRepository: application/billing.ts declares
    // neither method, so adapters/billing.ts has no TS price read. The
    // selected-price read stays the SELECTED_TARGET_PRICE owner kind; the
    // current-price owner kind was retired fail-closed (the native admin
    // and forecast commands own that SQL directly).
    expect(ts).not.toContain('selectedTargetPrice');
    expect(ts).not.toContain('currentTargetPrice');
    expect(targetTs).toContain("assignedPrice:(value0,value1)=>nativeBillingOwnerQuery(c,'selected_target_price',[value0,value1])");
    // The identical assigned-price read shares one owner kind with the
    // selected-price read; no TypeScript SELECT is left for the family.
    expect(rs).toContain('"selected_target_price"');
    expect(rs).not.toContain('"current_target_price"');
    expect(ts).not.toContain('.query(');
    expect(targetTs).not.toContain('.query(');
  });
});

describe('Billing target statements owner-local read tail', () => {
  it('reads approved and provider statements by one typed owner kind with only positional binds', async () => {
    const ts = await billingTs('adapters/billing-target.ts');
    const rs = await rsOwnerKinds();
    expect(ts).toContain("'target_statements',[value0,value1]");
    expect(ts.split("'target_statements'").length - 1).toBe(2);
    expect(rs).toContain('"target_statements"');
    expect(ts).not.toContain('.query(');
  });
});
