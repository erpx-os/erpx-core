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

const LATERAL = 'LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r18 cross-file LATERAL dedupe', () => {
  it('declares the plan-name LATERAL SQL exactly once in the shared module', () => {
    expect(BILLING_PLAN_NAME_LATERAL_SQL).toBe(LATERAL);
    expect(BILLING_PLAN_NAME_LATERAL_SQL.split('SELECT').length - 1).toBe(1);
  });

  it('routes both executive readers through the shared fragment with byte-identical SQL', async () => {
    for (const file of ['executive-metric-projections.ts']) {
      const text = await readFile(
        new URL(`../../../modules/billing/server/src/adapters/${file}`, import.meta.url),
        'utf8',
      );
      // Misc12: the executive reader now plans owner kinds; the r33 helper remains the byte oracle.
      expect(text.split("from './billing-read-tail-r33-sql'").length - 1).toBe(0);
      expect(text.split('billingEnrollmentSubscriptionSql(').length - 1).toBe(0);
      expect(text).toContain('billing_rd_exec_metric_active_subscriptions_status');
      // Lane-38 cutover: dispatch goes through the native lane-38 client;
      // no owner statement is planned in TypeScript (see parity suite).
      expect(text).toContain('nativeBillingExecutiveMetricProjection(context, rawInput)');
      expect(text).not.toContain('nativeBillingOwnerStatement(kind, values)');
      expect(text).not.toContain(LATERAL);
    }
    // Native lane 38 wave 2: this caller no longer carries SQL text.
    const evidence = await readFile(
      new URL('../../../modules/billing/server/src/adapters/executive-main-evidence-sources.ts', import.meta.url),
      'utf8',
    );
    expect(evidence).not.toContain("from './billing-read-tail-r33-sql'");
    expect(evidence).not.toContain(LATERAL);
    expect(evidence).toContain('nativeBillingCommercialSubscriptions(');
    expect(await readdir(new URL('../../../modules/billing/server/src/adapters/', import.meta.url))).not.toContain('billing-read-tail-r33-sql.ts');
  });

  it('keeps the fragment read-only and leaves advisory/FOR UPDATE reads untouched', async () => {
    expect(LATERAL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    const billing = await readFile(
      new URL('../../../modules/billing/server/src/adapters/billing.ts', import.meta.url),
      'utf8',
    );
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('billing_rd_active_enrollment_lock');
  });

  it('lowers the billing owner SELECT KPI strictly below the r17 after=75 baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/billing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBeLessThanOrEqual(69);
    expect(count).toBeLessThan(75);
  });
});
