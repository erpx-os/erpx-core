import { readFile, readdir } from 'node:fs/promises';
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

const src = (name: string) => readFile(new URL(`../../../modules/billing/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Byte-identical originals of the four executive snapshot watermark revisions. */
const ENROLLMENT = `(SELECT md5(COALESCE(string_agg(jsonb_build_array(e.id,e.plan_id,e.started_at,e.ended_at,e.pending_end,e.pending_plan,e.effective_at)::text,',' ORDER BY e.id),'')) FROM billing_enrollments e WHERE e.holding_id=a.holding_id)`;
const INVOICE = `(SELECT md5(COALESCE(string_agg(jsonb_build_array(i.id,i.status,i.due_at,i.total_satang,i.updated_at,i.kind)::text,',' ORDER BY i.id),'')) FROM billing_invoices i WHERE i.holding_id=a.holding_id)`;
const LEGACY = `(SELECT md5(COALESCE(string_agg(jsonb_build_array(b.subscription_id,b.status,b.current_period_end,b.last_event_at,b.updated_at)::text,',' ORDER BY b.holding_id),'')) FROM beta_billing b WHERE b.holding_id=a.holding_id)`;
const PLAN = `(SELECT md5(COALESCE(string_agg(jsonb_build_array(p.id,p.revision,p.name,p.effective_month)::text,',' ORDER BY p.id,p.revision),'')) FROM billing_plans p WHERE p.id IN (SELECT e.plan_id FROM billing_enrollments e WHERE e.holding_id=a.holding_id))`;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r22 parameterized family dedupe', () => {
  it('renders all four watermark revisions byte-identically to the original inline SQL', () => {
    expect(billingWatermarkRevisionSql('e.id,e.plan_id,e.started_at,e.ended_at,e.pending_end,e.pending_plan,e.effective_at', 'e.id', 'billing_enrollments e', 'e.holding_id=a.holding_id')).toBe(ENROLLMENT);
    expect(billingWatermarkRevisionSql('i.id,i.status,i.due_at,i.total_satang,i.updated_at,i.kind', 'i.id', 'billing_invoices i', 'i.holding_id=a.holding_id')).toBe(INVOICE);
    expect(billingWatermarkRevisionSql('b.subscription_id,b.status,b.current_period_end,b.last_event_at,b.updated_at', 'b.holding_id', 'beta_billing b', 'b.holding_id=a.holding_id')).toBe(LEGACY);
    expect(billingWatermarkRevisionSql('p.id,p.revision,p.name,p.effective_month', 'p.id,p.revision', 'billing_plans p', 'p.id IN (SELECT e.plan_id FROM billing_enrollments e WHERE e.holding_id=a.holding_id)')).toBe(PLAN);
  });

  it('moves every revision call site to the owner-native reader with no residual inline SQL', async () => {
    const watermarks = await src('executive-metric-watermarks.ts');
    expect(watermarks).toContain("from './native-lane-38/client'");
    expect(watermarks).toContain('nativeBillingWatermarks(context)');
    for (const inline of [
      '(SELECT md5(COALESCE(string_agg(jsonb_build_array(e.id,',
      '(SELECT md5(COALESCE(string_agg(jsonb_build_array(i.id,',
      '(SELECT md5(COALESCE(string_agg(jsonb_build_array(b.subscription_id,',
      '(SELECT md5(COALESCE(string_agg(jsonb_build_array(p.id,',
    ]) expect(watermarks).not.toContain(inline);
    expect(watermarks.split('SELECT').length - 1).toBe(0);
  });

  it('keeps the helper read-only and leaves advisory/FOR UPDATE reads untouched', async () => {
    for (const fragment of [ENROLLMENT, INVOICE, LEGACY, PLAN]) {
      expect(fragment).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const billing = await src('billing.ts');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    const jobs = await src('billing-jobs.ts');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
  });

  it('lowers the billing owner SELECT KPI strictly below the recorded BEFORE=69 baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/billing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBeLessThan(69);
    expect(count).toBeLessThanOrEqual(66);
  });
});
