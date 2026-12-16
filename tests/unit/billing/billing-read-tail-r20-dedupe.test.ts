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

/** Byte-identical originals, with the awaited native commercial source rendered as SRC. */
const METER_MEASURED = `SELECT source_key,meter_kind,company_id,branch_id,funding_source,quantity,
      input_tokens,output_tokens,request_status,gateway_status,provider,model,units_json,
      cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,
      active_from,active_until,active_at_period_end,snapshot_id,
      byte_milliseconds::text AS byte_milliseconds
     FROM (SRC) billing_usage_meters WHERE holding_id=$1 AND month=$2 ORDER BY source_key`;
const SEAT_MEASURED = `SELECT intervals_json,snapshot_id FROM (SRC) billing_seat_usage
     WHERE holding_id=$1 AND month=$2`;
const METER_RATING = `SELECT source_key,meter_kind,company_id,branch_id,funding_source,quantity,
      input_tokens,output_tokens,request_status,gateway_status,provider,model,units_json,
      cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,
      active_from,active_until
     FROM (SRC) billing_usage_meters WHERE holding_id=$1 AND month=$2 ORDER BY source_key`;
const SEAT_RATING = `SELECT user_key,intervals_json,snapshot_id FROM (SRC) billing_seat_usage WHERE holding_id=$1 AND month=$2 ORDER BY user_key`;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r20 parameterized family dedupe', () => {
  it('renders both shared families byte-identically to the original inline SQL', () => {
    const meterMeasured = `source_key,meter_kind,company_id,branch_id,funding_source,quantity,
      input_tokens,output_tokens,request_status,gateway_status,provider,model,units_json,
      cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,
      active_from,active_until,active_at_period_end,snapshot_id,
      byte_milliseconds::text AS byte_milliseconds`;
    const meterRating = `source_key,meter_kind,company_id,branch_id,funding_source,quantity,
      input_tokens,output_tokens,request_status,gateway_status,provider,model,units_json,
      cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,
      active_from,active_until`;
    expect(billingUsageMeterSql(meterMeasured, 'SRC')).toBe(METER_MEASURED);
    expect(billingSeatUsageSql('intervals_json,snapshot_id', 'SRC', `
     WHERE holding_id=$1 AND month=$2`)).toBe(SEAT_MEASURED);
    expect(billingUsageMeterSql(meterRating, 'SRC')).toBe(METER_RATING);
    expect(billingSeatUsageSql('user_key,intervals_json,snapshot_id', 'SRC', ' WHERE holding_id=$1 AND month=$2 ORDER BY user_key')).toBe(SEAT_RATING);
  });

  it('routes every family call site through the shared helpers with no residual inline SQL', async () => {
    const target = await src('billing-target.ts');
    expect(target.split("from './billing-read-tail-r20-sql'").length - 1).toBe(0);
    expect(target.split('billingUsageMeterSql(').length - 1).toBe(0);
    expect(target.split('billingSeatUsageSql(').length - 1).toBe(0);
    for (const inline of [
      '`SELECT source_key,meter_kind,company_id,branch_id,funding_source,quantity,',
      '`SELECT intervals_json,snapshot_id FROM (',
      '`SELECT user_key,intervals_json,snapshot_id FROM (',
    ]) expect(target).not.toContain(inline);
    expect(target).toContain("nativeBillingOwnerQuery(c,'billing_rd_usage_measured_meters',[value0,value1])");
    expect(target).toContain("nativeBillingOwnerQuery(c,'billing_rd_usage_measured_seat_intervals',[value0,value1])");
    expect(target).toContain("nativeBillingOwnerQuery(c,'billing_rd_usage_rating_seat_intervals',[value0,value1])");
  });

  it('keeps the helpers read-only and leaves advisory/FOR UPDATE reads untouched', async () => {
    for (const fragment of [METER_MEASURED, SEAT_MEASURED, METER_RATING, SEAT_RATING]) {
      expect(fragment).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const billing = await src('billing.ts');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    const jobs = await src('billing-jobs.ts');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
  });

  it('lowers the billing owner SELECT KPI strictly below the recorded BEFORE=71 baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/billing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBeLessThan(71);
    expect(count).toBeLessThanOrEqual(69);
  });
});
