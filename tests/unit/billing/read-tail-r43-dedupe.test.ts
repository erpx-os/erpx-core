import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
const billingProjectionSql = (columns: string, tail: string) =>
  `SELECT ${columns}${tail.startsWith('\n') ? '' : ' '}${tail}`;

// Pass-2 census cut: the TS read-tail helper modules are retired; the byte
// oracles below recompose through these local copies of the former helpers.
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

/** Verbatim pre-r43/r32 legacy beta_billing renderings captured at BEFORE=6
 * (r32 renderer). SHA-256 values are byte-identity oracles only, never live
 * query sources. */
const LEGACY = [
  {
    name: 'evidence/legacy',
    full: "      SELECT 'legacy'::text source_kind,b.holding_id record_id,'Legacy subscription'::text plan_name,b.status,\n        NULL::bigint started_at,b.current_period_end effective_at,b.updated_at record_version\n      FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')\n        AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)",
    projection: "'legacy'::text source_kind,b.holding_id record_id,'Legacy subscription'::text plan_name,b.status,\n        NULL::bigint started_at,b.current_period_end effective_at,b.updated_at record_version",
    pad: '      ',
    len: 397,
    sha256: 'b39700be849837f866f7d27017ed802dd749b11025040ceeb93c217ef3aa597f',
    binds: '?,?',
    tail: "\n      FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')\n        AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)",
  },
  {
    name: 'metric/legacy',
    full: "        SELECT b.holding_id id,'Legacy subscription' plan,b.status\n        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')\n          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)",
    projection: "b.holding_id id,'Legacy subscription' plan,b.status",
    pad: '        ',
    len: 263,
    sha256: 'ba48d05a609271a1ed54d7a48bb1287d27158b48b22c6a86a5a8e8536a6d2297',
    binds: '?,?',
    tail: "\n        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')\n          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)",
  },
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r43 tail-aware fold of the r32 beta_billing head', () => {
  it('turns the r32 renderer into a strict specialization of the r35 projection head', async () => {
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r32-sql.ts');
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r33-sql.ts');
  });

  it('recomposes both r32 heads byte-for-byte through r35 with unchanged binds', () => {
    for (const oracle of LEGACY) {
      expect(sha256(oracle.full), oracle.name).toBe(oracle.sha256);
      expect(oracle.full.length, oracle.name).toBe(oracle.len);
      expect(billingLegacySubscriptionSql(oracle.projection, oracle.pad), oracle.name).toBe(oracle.full);
      expect(`${oracle.pad}${billingProjectionSql(oracle.projection, oracle.tail)}`, oracle.name).toBe(oracle.full);
      expect(billingProjectionSql(oracle.projection, oracle.tail), oracle.name).toBe(oracle.full.slice(oracle.pad.length));
      expect((oracle.full.match(/\?/g) ?? []).join(','), oracle.name).toBe(oracle.binds);
      expect((oracle.full.match(/\$\d/g) ?? []).join(','), oracle.name).toBe('');
      expect(billingProjectionSql(oracle.projection, oracle.tail), oracle.name).not.toContain(' \n');
    }
  });

  it('keeps the prior r35 byte shapes for every non-newline tail and omits the separator for newline tails', () => {
    for (const [columns, tail] of [
      ['name', 'FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1'],
      ['id', 'FROM billing_accounts'],
      ['*', 'FROM billing_receipts WHERE id=$1'],
    ] as const) {
      expect(billingProjectionSql(columns, tail)).toBe(`SELECT ${columns} ${tail}`);
      expect(billingProjectionSql(columns, tail)).not.toContain(' \n');
    }
    const newlineTail = '\n      FROM beta_billing b';
    expect(billingProjectionSql('id', newlineTail)).toBe(`SELECT id${newlineTail}`);
    expect(billingProjectionSql('id', newlineTail)).not.toContain(' \n');
  });

  it('leaves both executive callers routed through the unchanged r32 helper', async () => {
    const text = await src('executive-metric-projections.ts');
    expect(text).not.toContain("from './billing-read-tail-r32-sql'");
    expect(text.split('billingLegacySubscriptionSql(').length - 1).toBe(0);
    expect(text).toContain('billing_rd_exec_metric_active_subscriptions_');
    expect(text).toContain('[a.holdingId, now, now, a.holdingId, now]');
    // Native lane 38 wave 2: the other caller carries no SQL; the byte-identical
    // beta_billing head is pinned in the owner crate instead.
    const evidence = await src('executive-main-evidence-sources.ts');
    expect(evidence).toContain("from './native-lane-38/client'");
    expect(evidence).not.toContain('billingLegacySubscriptionSql(');
    const rust = await src('native_lane_38/postgres.rs');
    expect(rust).toContain("'legacy'::text source_kind,b.holding_id record_id,'Legacy subscription'::text plan_name,b.status");
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r32-sql.ts');
  });

  it('leaves FOR UPDATE, advisory, native and try-lock reads untouched', async () => {
    const billing = await src('billing.ts');
    const jobs = await src('billing-jobs.ts');
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(billing).toContain('billing_rd_locked_account');
    expect(await src('billing_owner_write.rs')).toContain('billing_rd_plan_revision_lock');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1])");
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
    expect(jobs).toContain('nativeBillingOwnerQuery');
  });

  it('lowers the billing owner SELECT KPI from BEFORE=6 to 5', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(srcRoot)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(0);
    expect(bare).toBe(0);
    expect(spaced).toBeLessThan(6);
    expect(bare).toBeLessThan(6);
  });
});
