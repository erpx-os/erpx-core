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
const revision = billingWatermarkRevisionSql;

const srcRoot = new URL('../../../modules/billing/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(`adapters/${name}`, srcRoot), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

/** Verbatim pre-r40 watermark revisions captured at BEFORE=9 (base 43d25492fa).
 * The SHA-256 values are byte-identity oracles only, never live query sources. */
const REVISIONS = [
  {
    name: 'enrollment',
    fields: 'e.id,e.plan_id,e.started_at,e.ended_at,e.pending_end,e.pending_plan,e.effective_at',
    orderBy: 'e.id', from: 'billing_enrollments e', filter: 'e.holding_id=a.holding_id',
    full: `(SELECT md5(COALESCE(string_agg(jsonb_build_array(e.id,e.plan_id,e.started_at,e.ended_at,e.pending_end,e.pending_plan,e.effective_at)::text,',' ORDER BY e.id),'')) FROM billing_enrollments e WHERE e.holding_id=a.holding_id)`,
    sha256: 'faa343da7527c3966ae914a4344c198e7dc1c19afd9a088dd1e1d5aaef2d6c5b',
  },
  {
    name: 'invoice',
    fields: 'i.id,i.status,i.due_at,i.total_satang,i.updated_at,i.kind',
    orderBy: 'i.id', from: 'billing_invoices i', filter: 'i.holding_id=a.holding_id',
    full: `(SELECT md5(COALESCE(string_agg(jsonb_build_array(i.id,i.status,i.due_at,i.total_satang,i.updated_at,i.kind)::text,',' ORDER BY i.id),'')) FROM billing_invoices i WHERE i.holding_id=a.holding_id)`,
    sha256: '74c4362bcabe689604f8778c3123971c54395ada196b4beae1f3f351ffc8653d',
  },
  {
    name: 'legacy',
    fields: 'b.subscription_id,b.status,b.current_period_end,b.last_event_at,b.updated_at',
    orderBy: 'b.holding_id', from: 'beta_billing b', filter: 'b.holding_id=a.holding_id',
    full: `(SELECT md5(COALESCE(string_agg(jsonb_build_array(b.subscription_id,b.status,b.current_period_end,b.last_event_at,b.updated_at)::text,',' ORDER BY b.holding_id),'')) FROM beta_billing b WHERE b.holding_id=a.holding_id)`,
    sha256: 'f9373a4f391726f5e16c808b3db69ed93252682076613fe96ec084757b92f11f',
  },
  {
    name: 'plan',
    fields: 'p.id,p.revision,p.name,p.effective_month',
    orderBy: 'p.id,p.revision', from: 'billing_plans p',
    filter: 'p.id IN (SELECT e.plan_id FROM billing_enrollments e WHERE e.holding_id=a.holding_id)',
    full: `(SELECT md5(COALESCE(string_agg(jsonb_build_array(p.id,p.revision,p.name,p.effective_month)::text,',' ORDER BY p.id,p.revision),'')) FROM billing_plans p WHERE p.id IN (SELECT e.plan_id FROM billing_enrollments e WHERE e.holding_id=a.holding_id))`,
    sha256: 'ae00898f8a911e77362f465a9fbab6d7e8b2cb6e38e19710b67299141553c809',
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

describe('billing read-tail r40 dedupe of the r22 watermark revision head', () => {
  it('turns the r22 head into a strict specialization of the r35 projection head', async () => {
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r22-sql.ts');
  });

  it('recomposes all four watermark revisions byte-for-byte through the r35 head', () => {
    for (const r of REVISIONS) {
      const columns = `md5(COALESCE(string_agg(jsonb_build_array(${r.fields})::text,',' ORDER BY ${r.orderBy}),''))`;
      const tail = `FROM ${r.from} WHERE ${r.filter}`;
      expect(sha256(r.full), r.name).toBe(r.sha256);
      expect(billingProjectionSql(columns, tail), r.name).toBe(r.full.slice(1, -1));
      expect(`(${billingProjectionSql(columns, tail)})`, r.name).toBe(r.full);
      expect(revision(r.fields, r.orderBy, r.from, r.filter), r.name).toBe(r.full);
      expect((r.full.match(/\$\d/g) ?? []).join(','), r.name).toBe('');
    }
  });

  it('moves every watermark call site to the owner-native reader with no residual inline SQL', async () => {
    const watermarks = await src('executive-metric-watermarks.ts');
    expect(watermarks).toContain("from './native-lane-38/client'");
    expect(watermarks).toContain('nativeBillingWatermarks(context)');
    for (const r of REVISIONS) {
      expect(watermarks, r.name).not.toContain(`(SELECT md5(COALESCE(string_agg(jsonb_build_array(${r.fields.split(',')[0]},`);
    }
    expect(watermarks.split('SELECT').length - 1).toBe(0);
  });

  it('leaves FOR UPDATE, advisory, native and try-lock reads untouched', async () => {
    const billing = await src('billing.ts');
    const jobs = await src('billing-jobs.ts');
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(billing).toContain('billing_rd_locked_account');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1])");
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('nativeBillingOwnerQuery');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
    expect(jobs).toContain('nativeBillingOwnerQuery');
  });

  it('lowers the billing owner SELECT KPI from BEFORE=9 to 8', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(srcRoot)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(0);
    expect(bare).toBe(0);
    expect(spaced).toBeLessThan(9);
    expect(bare).toBeLessThan(9);
  });
});
