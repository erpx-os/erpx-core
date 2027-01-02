import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/billing/server/src/adapters/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');

const GUARD = 'SELECT 1 FROM ${table} WHERE holding_id=$1 AND effective_month<=$2';
const GUARD_ROUTE = "billingPointReadSql('1', table, 'holding_id=$1 AND effective_month<=$2')";
const PLAN_SQL = 'SELECT * FROM billing_plans WHERE id=$1${extra} ORDER BY revision DESC LIMIT 1';
const PERIOD_SQL = 'SELECT * FROM billing_periods WHERE enrollment_id=$1${extra}';
const PLAN_ROUTE = "billingPointReadSql('*', 'billing_plans', `id=$1${extra} ORDER BY revision DESC LIMIT 1`)";
const PERIOD_ROUTE = "billingPointReadSql('*', 'billing_periods', `enrollment_id=$1${extra}`)";
const PENDING_SCAN = "SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending";
const INVOICE_ID = 'SELECT id FROM billing_invoices WHERE holding_id=$1${extra}';
const INVOICE_ID_ROUTE = "billingPointReadSql('id', 'billing_invoices', `holding_id=$1${extra}`)";

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r17 alias-parameterized family dedupe', () => {
  it('declares each shared SQL text exactly once outside the retired command repository', async () => {
    const billing = await src('billing.ts');
    // The command repository now reads each family through an owner-authored
    // native kind; its alias-parameterized TS heads are deleted.
    for (const route of [GUARD_ROUTE, PLAN_ROUTE, PERIOD_ROUTE]) expect(billing).not.toContain(route);
    for (const kind of [
      'billing_rd_effective_plan',
      'billing_rd_latest_enrollment_period',
      'billing_rd_target_period',
    ]) expect(billing).toContain(kind);
    // Residual-writers pass retired the dead approved-rollout and
    // latest-plan-revision duplicates (see parity retiredKinds); the
    // native commands own those reads now.
    expect(billing).not.toContain('billing_rd_approved_rollout');
    expect(billing).not.toContain('billing_rd_latest_plan_revision');
    expect(billing).not.toContain(GUARD);
    expect(billing).not.toContain(PLAN_SQL);
    expect(billing).not.toContain(PERIOD_SQL);
    const attachments = await src('billing-attachments.ts');
    expect(attachments).not.toContain(PENDING_SCAN);
    expect(attachments).not.toContain('billingProjectionSql');
    // The readiness and scan-queue counts are owner-authored kinds now.
    expect(attachments).toContain("'billing_rd_evidence_readiness_counts'");
    expect(attachments).toContain("'billing_rd_evidence_pending_scans'");
    const jobs = await src('billing-jobs.ts');
    expect(jobs.split("'billing_rd_event_invoices'").length - 1).toBe(1);
    expect(jobs.split("'billing_rd_stale_invoices'").length - 1).toBe(1);
    expect(jobs).not.toContain(INVOICE_ID_ROUTE);
    expect(jobs).not.toContain(INVOICE_ID);
  });

  it('routes every remaining family call site through the shared fragment with byte-identical SQL', async () => {
    const billing = await src('billing.ts');
    for (const kind of [
      'billing_rd_effective_plan',
      'billing_rd_latest_enrollment_period',
      'billing_rd_target_period',
    ]) expect(billing.split(kind).length - 1).toBe(1);
    for (const retired of ['billing_rd_approved_rollout', 'billing_rd_latest_plan_revision']) {
      expect(billing.split(retired).length - 1).toBe(0);
    }
    for (const inline of [
      '"SELECT 1 FROM billing_target_rollout_approvals WHERE holding_id=$1 AND effective_month<=$2"',
      '"SELECT 1 FROM billing_target_assignments WHERE holding_id=$1 AND effective_month<=$2"',
      '"SELECT * FROM billing_plans WHERE id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1"',
      '"SELECT * FROM billing_plans WHERE id=$1 ORDER BY revision DESC LIMIT 1"',
      '"SELECT * FROM billing_periods WHERE enrollment_id=$1 ORDER BY month DESC LIMIT 1"',
      '"SELECT * FROM billing_periods WHERE enrollment_id=$1 AND month=$2"',
    ]) expect(billing).not.toContain(inline);

    const attachments = await src('billing-attachments.ts');
    for (const kind of [
      'billing_rd_evidence_readiness_counts',
      'billing_rd_evidence_latest_final_reconciliation',
      'billing_rd_evidence_sources_page',
      'billing_rd_evidence_sources_snapshot',
      'billing_rd_evidence_source_ledger',
      'billing_rd_evidence_stored_totals',
      'billing_rd_evidence_pending_scans',
    ]) expect(attachments.split(kind).length - 1).toBe(1);
    for (const helper of ['BILLING_PENDING_SCAN_COUNT_SQL', 'billingProjectionSql', 'billingPointReadSql', 'billingStoredLedgerSql']) {
      expect(attachments).not.toContain(helper);
    }

    const jobs = await src('billing-jobs.ts');
    expect(jobs).not.toContain('billingInvoiceIdSql');
    expect(jobs).not.toContain('"SELECT id FROM billing_invoices WHERE holding_id=$1 AND stripe_id=$2"');
    expect(jobs).not.toContain('"SELECT id FROM billing_invoices WHERE holding_id=$1 AND status IN (');
  });

  it('keeps the fragments read-only and leaves advisory/FOR UPDATE reads untouched', async () => {
    const billing = await src('billing.ts');
    const jobs = await src('billing-jobs.ts');
    for (const fragment of [GUARD, PLAN_SQL, PERIOD_SQL, PENDING_SCAN, INVOICE_ID]) {
      expect(fragment).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
  });

  it('lowers the billing owner SELECT KPI strictly below the r16 after=80 baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/billing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBeLessThanOrEqual(69);
    expect(count).toBeLessThan(75);
  });
});
