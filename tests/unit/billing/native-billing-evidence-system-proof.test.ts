import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const root = new URL('../../../', import.meta.url);
const src = (p: string) => readFile(new URL(p, root), 'utf8');

describe('native Billing evidence scan-drain worker system proof', () => {
  it('sends the dedicated evidence system proof only without cookie or session headers, and stamps no role', async () => {
    const adapter = await src('modules/billing/server/src/adapters/billing-attachments.ts');
    expect(adapter).toContain("headers['x-erpx-billing-evidence-system']");
    expect(adapter).toContain('process.env.ERPX_BILLING_EVIDENCE_SYSTEM_SECRET');
    expect(adapter).toContain('!cookie && !CONTEXT_HEADERS.some((name) => incoming.get(name))');
    expect(adapter).not.toContain('ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET');
    expect(adapter).not.toContain('x-erpx-owner-write-system');
    expect(adapter).not.toContain('platform_admin');
    expect(adapter).not.toContain("headers['x-erpx-context-user']");
    expect(adapter).not.toContain("headers['x-erpx-platform-role']");
  });

  it('keeps the Rust system branch on the injected dedicated secret with session precedence and h003 denial', async () => {
    const backend = await src('modules/billing/server/src/adapters/evidence_scan_backend.rs');
    expect(backend).toContain('fn system_proof(');
    expect(backend).toContain('system_secret: Option<String>');
    expect(backend).toContain('system_secret: None');
    expect(backend).toContain('self.system_secret.as_deref()');
    expect(backend).not.toContain('ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET');
    expect(backend).not.toContain('std::env::var');
    expect(backend).toContain('fn has_session_headers(');
    expect(backend).toContain('"cookie"');
    expect(backend).toContain('"x-erpx-context-expires-at"');
    expect(backend).toContain('!has_session_headers(request.headers)');
    expect(backend).toContain('BILLING_EVIDENCE_SCAN_BACKEND_UNAVAILABLE');
    expect(backend).toContain('ERPX_NOT_CUSTOMER');
    expect(backend).toContain('actor.require_evidence_upload(&self.holding_id, self.ports.now())?;');
    expect(backend).toContain('pub fn fail_closed(holding_id: HoldingId) -> Self');
  });

  it('scopes the scan claim and source read to the bound holding', async () => {
    const postgres = await src('modules/billing/server/src/adapters/evidence_scan_postgres.rs');
    expect(postgres).toContain('holding_id: HoldingId');
    expect(postgres).toContain('JOIN billing_evidence e ON e.id=a.evidence_id');
    expect(postgres).toContain('e.holding_id=$4');
    expect(postgres).toContain('holding_id=$2');
  });

  it('delivers the dedicated secret to the Rust instance and the reconcile child, distinct from the owner-write secret', async () => {
    const boot = await src('scripts/testing/boot-suite-composition.ts');
    expect(boot).toContain('ERPX_BILLING_EVIDENCE_SYSTEM_SECRET: billingEvidenceSecret');
    expect(boot).toContain('const billingEvidenceSecret = randomBytes(32).toString(\'hex\')');
    const composition = await src('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('std::env::var("ERPX_BILLING_EVIDENCE_SYSTEM_SECRET")');
  });

  it('keeps both worker callers on the empty-headers shape the adapter proof covers', async () => {
    const jobs = await src('platform/runtime/server/src/adapters/runtime/jobs.ts');
    const reconcile = await src('scripts/local/reconcile-attachments.ts');
    expect(jobs).toContain('nativeDrainBillingEvidenceScans(new Headers(),binding.slug,host)');
    expect(reconcile).toContain('nativeDrainBillingEvidenceScans(new Headers(),slug,host,{limit:100,offlineMigration:true})');
  });

  it('fails loud on malformed billing drain cohort configs instead of silently skipping customers', async () => {
    const reconcile = await src('scripts/local/reconcile-attachments.ts');
    const billing = reconcile.slice(reconcile.indexOf('const cohortTrios'), reconcile.indexOf('const runtime='));
    expect(billing).toContain('BILLING_DRAIN_CONFIG_MALFORMED');
    expect(billing).toContain('!Array.isArray(parsed.holdings)');
    expect(billing).toContain('HOLDING_SLUG_AMBIGUOUS:');
    expect(billing).toContain('BILLING_DRAIN_TARGET_MISMATCH:');
    expect(billing).toContain('BILLING_DRAIN_TARGET_UNRESOLVED:');
    expect(billing).toContain("typeof h.host==='string'");
    expect(billing).toContain('new URL(h.origin as string).host');
    expect(billing).not.toContain('if(!registered) continue');
    expect(billing).not.toContain('catch{}');
    expect(reconcile).not.toContain('slot.internal');
  });

  it('accounts every selected billing binding as drained customer or explicit internal h003, in snapshot and final receipt', async () => {
    const reconcile = await src('scripts/local/reconcile-attachments.ts');
    const filesLoop = reconcile.slice(reconcile.indexOf('for(const slot of selectedSlots)'), reconcile.indexOf('let billingScanned'));
    const billing = reconcile.slice(reconcile.indexOf('const cohortTrios'), reconcile.indexOf('const runtime='));
    expect(filesLoop).not.toContain('h003');
    expect(billing).toContain("binding.id==='h003'");
    expect(billing).toContain('billingSkippedInternal.push(binding.id)');
    expect(billing).toContain('billingDrained[binding.id]=');
    expect(billing).toContain('drained+=batch');
    expect(billing).toContain('billingScanned+=batch');
    expect(reconcile).toContain('billingScanned,billingDrained,billingSkippedInternal,gateReady');
    expect(reconcile).toContain('billingScanned,billingDrained,billingSkippedInternal,scanner');
    expect(reconcile.indexOf('const billingDrained')).toBeLessThan(reconcile.indexOf('const bindings='));
  });
});
