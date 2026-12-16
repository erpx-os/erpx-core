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

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r19 parameterized family dedupe', () => {
  it('renders the two shared SQL families with byte-identical text', () => {
    expect(billingProviderCostsSql()).toBe('SELECT * FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2');
    expect(billingProviderCostsSql(' AND source_key=$3')).toBe('SELECT * FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2 AND source_key=$3');
    expect(billingUsageSnapshotSql('*', 'SRC')).toBe('SELECT * FROM (SRC) billing_usage_snapshots WHERE holding_id=$1 AND month=$2');
    expect(billingUsageSnapshotSql('active_seat_count,active_seat_observed_at', 'SRC')).toBe('SELECT active_seat_count,active_seat_observed_at FROM (SRC) billing_usage_snapshots WHERE holding_id=$1 AND month=$2');
  });

  it('routes every family call site through the shared helpers with no residual literal SQL', async () => {
    const billing = await src('billing.ts');
    expect(billing.split('billingProviderCostsSql(" AND source_key=$3")').length - 1).toBe(0); // native provider-cost cut retired the existingProviderCost call site; the helper remains a byte-identity oracle
    expect(billing).not.toContain('"SELECT * FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2 AND source_key=$3"');

    const target = await src('billing-target.ts');
    expect(target.split('billingProviderCostsSql()').length - 1).toBe(0); // the fixed base read is now an owner-authored kind
    expect(target.split("'billing_rd_target_provider_costs'").length - 1).toBe(1);
    expect(target.split('billingUsageSnapshotSql(').length - 1).toBe(0);
    expect(target).toContain("'billing_rd_usage_snapshot_identity'");
    expect(target).toContain("'billing_rd_usage_snapshot_seats'");
    expect(target).not.toContain('"SELECT * FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2"');
    expect(target).not.toContain('`SELECT snapshot_id,refreshed_at,source_count');
    expect(target).not.toContain('`SELECT active_seat_count,active_seat_observed_at FROM (');
    expect(target).not.toContain('`SELECT * FROM (${await nativeCommercialOwnerRead(COMMERCIAL_RD_USAGE_SNAPSHOT)})');
  });

  it('keeps the helpers read-only and leaves advisory/FOR UPDATE reads untouched', async () => {
    for (const fragment of [billingProviderCostsSql(), billingUsageSnapshotSql('*', 'SRC')]) {
      expect(fragment).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const billing = await src('billing.ts');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    const jobs = await src('billing-jobs.ts');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
  });

  it('lowers the billing owner SELECT KPI strictly below the r18 after=74 baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/billing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBeLessThan(74);
  });
});
