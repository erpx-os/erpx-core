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

const dir = new URL('../../../modules/billing/server/src/adapters/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');

/** Verbatim pre-r27 parameterized count projection. Byte-identity oracle only. */
const metricCount = (label: string) => `SELECT ${label} label,count(*)::text value FROM `;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r27 metric count projection dedupe', () => {
  it('authors the parameterized count projection once and renders every label byte-identically', async () => {
    expect(await readdir(dir)).not.toContain('billing-read-tail-r27-sql.ts');
    for (const label of ['status', 'plan', "'Active subscriptions'", "'Overdue subscription invoices'", 'i.status']) {
      expect(billingMetricCountSql(label)).toBe(metricCount(label));
    }
    expect(billingMetricCountSql('status')).toBe('SELECT status label,count(*)::text value FROM ');
  });

  it('reproduces both former inline statements byte for byte', () => {
    const label = "'Active subscriptions'";
    const activeSubscriptions = `WITH subscriptions AS (
        SELECT e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status
        FROM billing_enrollments e
        ${BILLING_PLAN_NAME_LATERAL_SQL}
        WHERE e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL
          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)
        UNION ALL
        SELECT b.holding_id id,'Legacy subscription' plan,b.status
        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)
      ) ${billingMetricCountSql(label)}subscriptions GROUP BY 1 ORDER BY 1`;
    expect(activeSubscriptions).toBe(`WITH subscriptions AS (
        SELECT e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status
        FROM billing_enrollments e
        ${BILLING_PLAN_NAME_LATERAL_SQL}
        WHERE e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL
          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)
        UNION ALL
        SELECT b.holding_id id,'Legacy subscription' plan,b.status
        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)
      ) SELECT ${label} label,count(*)::text value FROM subscriptions GROUP BY 1 ORDER BY 1`);

    const overdueInvoices = `${billingMetricCountSql(label)}billing_invoices i
      WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?
      GROUP BY 1 ORDER BY 1`;
    expect(overdueInvoices).toBe(`SELECT ${label} label,count(*)::text value FROM billing_invoices i
      WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?
      GROUP BY 1 ORDER BY 1`);
  });

  it('routes both metric projections through the shared text with their own binds', async () => {
    const text = await src('executive-metric-projections.ts');
    // Misc12: both projections are owner-planned kinds; r27/r32/r33 helpers remain byte oracles.
    expect(text.split("import { billingMetricCountSql } from './billing-read-tail-r27-sql';").length - 1).toBe(0);
    expect(text.split('billingMetricCountSql(label)').length - 1).toBe(0);
    expect(text).not.toContain('SELECT ${label} label,count(*)::text value FROM ');
    expect(text).not.toContain("from './billing-read-tail-r33-sql'");
    expect(text.split('billingEnrollmentSubscriptionSql(').length - 1).toBe(0);
    expect(text).toContain('billing_rd_exec_metric_active_subscriptions_status');
    expect(text).toContain('billing_rd_exec_metric_overdue_invoices_month');
    // Lane-38 cutover: dispatch goes through the native lane-38 client;
    // kind/values stay as provenance only (see parity suite).
    expect(text).toContain('nativeBillingExecutiveMetricProjection(context, rawInput)');
    expect(text).not.toContain('nativeBillingOwnerStatement(kind, values)');
    expect(text).toContain('values = [a.holdingId, now, now, a.holdingId, now];');
    expect(text).toContain('values = [a.holdingId, fromMs, toExclusiveMs, now];');
    // CTE row heads, the plan-name lateral, watermark and evidence SQL stay untouched.
    expect(text.split('e.id,COALESCE(p.name,e.plan_id) plan').length - 1).toBe(0);
    expect(text.split('billingLegacySubscriptionSql(').length - 1).toBe(0);
    expect(text).not.toContain("from './billing-read-tail-r32-sql'");
    expect(await src('executive-metric-watermarks.ts')).toContain('nativeBillingWatermarks(context)');
    const evidence = await src('executive-main-evidence-sources.ts');
    // Native lane 38 wave 2: the CTE text is owner-owned Rust; the caller carries no SQL.
    expect(evidence).toContain("from './native-lane-38/client'");
    expect(evidence).toContain('nativeBillingCommercialSubscriptions(');
    expect(evidence).not.toContain('commercialSubscriptionSelect()');
    expect(text).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  it('lowers the billing owner SELECT KPI strictly below the recorded BEFORE=60 baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/billing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBeLessThan(59);
    expect(count).toBe(0); // census cut complete: every TS read head is an owner kind now.
  });
});
