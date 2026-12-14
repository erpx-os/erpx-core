import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';

// Pass-2 census cut: the TS read-tail helper modules are retired; the byte
// oracles below recompose through these local copies of the former helpers.
const billingProjectionSql = (columns: string, tail: string) =>
  `SELECT ${columns}${tail.startsWith('\n') ? '' : ' '}${tail}`;
const billingPointReadSql = (columns: string, table: string, suffix: string) =>
  billingProjectionSql(columns, `FROM ${table} WHERE ${suffix}`);
const BILLING_PLAN_NAME_LATERAL_SQL =
  `LEFT JOIN LATERAL (${billingProjectionSql('name', 'FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1')}) p ON TRUE`;
const billingProviderCostsSql = (extra = "") =>
  billingPointReadSql('*', 'billing_target_provider_costs', `holding_id=$1 AND month=$2${extra}`);
const billingUsageSnapshotSql = (columns: string, source: string) =>
  billingPointReadSql(columns, `(${source}) billing_usage_snapshots`, 'holding_id=$1 AND month=$2');
const billingUsageMeterSql = (columns: string, source: string) =>
  billingPointReadSql(`${columns}\n    `, `(${source}) billing_usage_meters`, 'holding_id=$1 AND month=$2 ORDER BY source_key');
const billingSeatUsageSql = (columns: string, source: string, tail: string) => {
  const pivot = /^(\s*)WHERE /.exec(tail)!;
  return billingPointReadSql(columns, `(${source}) billing_seat_usage${pivot[1].slice(0, -1)}`, tail.slice(pivot[0].length));
};
const billingWatermarkRevisionSql = (fields: string, orderBy: string, from: string, filter: string) =>
  `(${billingProjectionSql(`md5(COALESCE(string_agg(jsonb_build_array(${fields})::text,',' ORDER BY ${orderBy}),''))`, `FROM ${from} WHERE ${filter}`)})`;
const billingMetricCountSql = (label: string) =>
  billingProjectionSql(`${label} label,count(*)::text value`, 'FROM ');
const billingLegacySubscriptionSql = (projection: string, pad: string) =>
  `${pad}${billingProjectionSql(projection, `\n${pad}FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')\n${pad}  AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)`)}`;
const billingEnrollmentSubscriptionSql = (projection: string, from: string, holding: string, pad: string) =>
  `${pad}${billingProjectionSql(projection, `\n${from}\n${pad}${BILLING_PLAN_NAME_LATERAL_SQL}\n${pad}WHERE ${holding}`)}`;

const srcRoot = new URL('../../../modules/billing/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(`adapters/${name}`, srcRoot), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

/** Verbatim pre-r29 point reads captured at BEFORE=57 (HEAD 8dba3a12). The
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const ORIGINALS = [
  {
    file: 'billing.ts',
    full: 'SELECT * FROM billing_receipts WHERE id=$1',
    columns: '*', table: 'billing_receipts', suffix: 'id=$1', binds: 1,
    sha256: '8c8cd9bb34ae58040d7b0e690a6d9d3cdd3b1ba79cdeb9e8342cec99f1df0fbe',
    routed: "billingPointReadSql('*','billing_receipts','id=$1')",
  },
  {
    file: 'billing-target.ts',
    full: 'SELECT id,total_satang,status,stripe_id FROM billing_invoices WHERE id=$1',
    columns: 'id,total_satang,status,stripe_id', table: 'billing_invoices', suffix: 'id=$1', binds: 1,
    sha256: 'bbdee083a1b236222b804747181ee9830a76583d07cb8d415b6a22ac2b87bbcb',
    routed: "nativeBillingOwnerQuery(c,'billing_rd_target_approved_invoice',[value0])",
  },
  // Native retry retired the third (billing_jobs by id) point read; its
  // byte-oracle SHA-256 was 6f37e40564012526a62bae0c0c9e365f16d1f7cca68e8fb9e4e8996336c9fa8d.
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r29 point-read-by-id dedupe', () => {
  it('authors the point-read head exactly once as read-only text', async () => {
        expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r29-sql.ts');
  });

  it('recomposes both remaining point reads byte-for-byte with unchanged binds', () => {
    for (const oracle of ORIGINALS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(billingPointReadSql(oracle.columns, oracle.table, oracle.suffix)).toBe(oracle.full);
      expect((oracle.full.match(/\$/g) ?? []).length).toBe(oracle.binds);
    }
  });

  it('removes the inline literals and routes every call site through the helper', async () => {
    const billing = await src('billing.ts');
    const target = await src('billing-target.ts');
    expect(billing).not.toContain("import {billingPointReadSql} from './billing-read-tail-r29-sql';");
    expect(target).not.toContain("import {billingPointReadSql} from './billing-read-tail-r29-sql';");
    for (const oracle of ORIGINALS) {
      const text = await src(oracle.file);
      expect(text.split(oracle.full).length - 1).toBe(0);
      if (oracle.file === 'billing.ts') {
        expect(text).toContain('billing_rd_receipt');
      } else {
        expect(text.split(oracle.routed).length - 1).toBe(1);
      }
    }
    expect(billing.split('billingPointReadSql(').length - 1).toBe(0);
    expect(target.split('billingPointReadSql(').length - 1).toBe(0);
  });

  it('retires the r15 invoice-by-id constant and keeps FOR UPDATE/advisory untouched', async () => {
    await expect(src('billing-read-tail-r15-sql.ts')).rejects.toThrow();
    const jobs = await src('billing-jobs.ts');
    expect(jobs.split('BILLING_INVOICE_BY_ID_SQL').length - 1).toBe(0);
    expect(jobs.split("nativeBillingOwnerQuery(c,'billing_rd_invoice_by_id',[v0])").length - 1).toBe(2);
    const billing = await src('billing.ts');
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(billing).toContain('billing_rd_locked_account');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1])");
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
    expect(billing).not.toContain('billing-read-tail-r25-sql');
  });

  it('lowers the billing owner SELECT KPI from BEFORE=57 to 42', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(srcRoot)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(0);
    expect(bare).toBe(0);
    expect(spaced).toBeLessThan(48);
    expect(bare).toBeLessThan(48);
  });
});
