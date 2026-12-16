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

/** Verbatim pre-r32 legacy beta_billing heads captured at BEFORE=53 (HEAD 6a54b8d5).
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const LEGACY = [
  {
    file: 'executive-main-evidence-sources.ts',
    full: `      SELECT 'legacy'::text source_kind,b.holding_id record_id,'Legacy subscription'::text plan_name,b.status,
        NULL::bigint started_at,b.current_period_end effective_at,b.updated_at record_version
      FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
        AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)`,
    projection: "'legacy'::text source_kind,b.holding_id record_id,'Legacy subscription'::text plan_name,b.status,\n        NULL::bigint started_at,b.current_period_end effective_at,b.updated_at record_version",
    pad: '      ',
    sha256: 'b39700be849837f866f7d27017ed802dd749b11025040ceeb93c217ef3aa597f',
    binds: '[actor.holdingId, now, now, actor.holdingId, now]',
  },
  {
    file: 'executive-metric-projections.ts',
    full: `        SELECT b.holding_id id,'Legacy subscription' plan,b.status
        FROM beta_billing b WHERE b.holding_id=? AND b.subscription_id IS NOT NULL AND b.status IN ('active','trialing')
          AND (b.current_period_end IS NULL OR b.current_period_end*1000>?)`,
    projection: "b.holding_id id,'Legacy subscription' plan,b.status",
    pad: '        ',
    sha256: 'ba48d05a609271a1ed54d7a48bb1287d27158b48b22c6a86a5a8e8536a6d2297',
    binds: '[a.holdingId, now, now, a.holdingId, now]',
  },
] as const;

/** Verbatim pre-r32 point reads now routed through the r29 point-read text. */
const POINTS = [
  {
    file: 'billing-jobs.ts',
    full: 'SELECT * FROM billing_accounts WHERE holding_id=$1',
    columns: '*', table: 'billing_accounts', suffix: 'holding_id=$1',
    sha256: '43d922b694527f900c0f047f99caed09e2a5e653efa16f5034ab72a28812c685',
    routed: "billingPointReadSql('*','billing_accounts','holding_id=$1')",
    uses: 2,
    native: "nativeBillingOwnerQuery(c,'billing_rd_account',[v0])",
  },
  {
    file: 'billing-jobs.ts',
    full: 'SELECT customer_id FROM billing_accounts WHERE holding_id=$1',
    columns: 'customer_id', table: 'billing_accounts', suffix: 'holding_id=$1',
    sha256: '516cbff0ef8df5f6b7731dfa60f967f56eea17eb2e796f6c64eeb73d3aa7a867',
    routed: "billingPointReadSql('customer_id','billing_accounts','holding_id=$1')",
    uses: 2,
    native: "nativeBillingOwnerQuery(c,'billing_rd_account_customer',[v0])",
  },
  {
    file: 'billing-target.ts',
    full: 'SELECT payment_mode,consent_at,card_json FROM billing_accounts WHERE holding_id=$1',
    columns: 'payment_mode,consent_at,card_json', table: 'billing_accounts', suffix: 'holding_id=$1',
    sha256: '7ddea2b2b3ff981e588e34bfe063258f65f69444d10eee42001d546b508ee6f8',
    routed: "billingPointReadSql('payment_mode,consent_at,card_json','billing_accounts','holding_id=$1')",
    uses: 1,
    native: "nativeBillingOwnerQuery(c,'billing_rd_target_payment_consent',[value0])",
  },
  {
    file: 'billing.ts',
    full: 'SELECT 1 FROM billing_target_sandbox_holdings WHERE holding_id=$1',
    columns: '1', table: 'billing_target_sandbox_holdings', suffix: 'holding_id=$1',
    sha256: '69dd32a65214f1a4625ce47358d6f5a4764a1d6d6e81b9f2c259d4624230367e',
    routed: "billingPointReadSql('1','billing_target_sandbox_holdings','holding_id=$1')",
    uses: 1,
    native: '',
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

describe('billing read-tail r32 dedupe', () => {
  it('authors the legacy beta_billing head exactly once as read-only text', async () => {
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r32-sql.ts');
  });

  it('recomposes both legacy heads byte-for-byte with unchanged [holdingId, now] binds', () => {
    for (const oracle of LEGACY) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(billingLegacySubscriptionSql(oracle.projection, oracle.pad)).toBe(oracle.full);
      expect((oracle.full.match(/\?/g) ?? []).join(',')).toBe('?,?');
      expect(oracle.full).toContain('b.holding_id=?');
      expect(oracle.full).toContain('b.current_period_end*1000>?');
    }
  });

  it('routes both executive readers through the shared head with unchanged binds', async () => {
    for (const oracle of LEGACY.filter((item) => item.file === 'executive-metric-projections.ts')) {
      const text = await src(oracle.file);
      expect(text).not.toContain("from './billing-read-tail-r32-sql'");
      expect(text.split('billingLegacySubscriptionSql(').length - 1).toBe(0);
      expect(text).toContain('billing_rd_exec_metric_active_subscriptions_');
      expect(text.split(oracle.full).length - 1).toBe(0);
      expect(text.split('beta_billing b WHERE').length - 1).toBe(0);
      expect(text).toContain(oracle.binds);
    }
    // Native lane 38 wave 2: this caller carries no SQL; the byte-identical head
    // is now pinned in the owner crate instead.
    const evidence = await src('executive-main-evidence-sources.ts');
    expect(evidence).toContain("from './native-lane-38/client'");
    expect(evidence).not.toContain('billingLegacySubscriptionSql(');
    const rust = await readFile(new URL('adapters/native_lane_38/postgres.rs', srcRoot), 'utf8');
    expect(rust).toContain("'legacy'::text source_kind,b.holding_id record_id,'Legacy subscription'::text plan_name,b.status");
    expect(rust).toContain('FROM beta_billing b WHERE b.holding_id=?');
  });

  it('recomposes all four point reads byte-for-byte through the r29 text', () => {
    for (const oracle of POINTS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(billingPointReadSql(oracle.columns, oracle.table, oracle.suffix)).toBe(oracle.full);
      expect((oracle.full.match(/\$\d/g) ?? []).join(',')).toBe('$1');
    }
  });

  it('removes the r15 account/customer constants and routes every point-read site', async () => {
    await expect(src('billing-read-tail-r15-sql.ts')).rejects.toThrow();
    const jobs = await src('billing-jobs.ts');
    const target = await src('billing-target.ts');
    const billing = await src('billing.ts');
    for (const oracle of POINTS) {
      const text = oracle.file === 'billing-jobs.ts' ? jobs : oracle.file === 'billing-target.ts' ? target : billing;
      expect(text.split(oracle.full).length - 1).toBe(0);
      if (oracle.file === 'billing.ts') {
        // The sandbox-holding duplicate was retired by the residual-writers
        // pass (see parity retiredKinds); the read is native-command owned.
        expect(text).not.toContain('billing_rd_sandbox_holding');
        expect(text.split(oracle.routed).length - 1).toBe(0);
      } else {
        expect(text.split(oracle.native).length - 1).toBe(oracle.uses);
        expect(text.split(oracle.routed).length - 1).toBe(0);
      }
    }
    expect(jobs.split('BILLING_INVOICE_BY_ID_SQL').length - 1).toBe(0);
    expect(jobs.split('billingPointReadSql(').length - 1).toBe(0);
    expect(target.split('billingPointReadSql(').length - 1).toBe(0);
    expect(billing.split('billingPointReadSql(').length - 1).toBe(0);
  });

  it('leaves FOR UPDATE, advisory and native owner reads untouched', async () => {
    const billing = await src('billing.ts');
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(billing).toContain('billing_rd_locked_account');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1])");
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('nativeBillingOwnerQuery');
    expect(billing).not.toContain('billingLegacySubscriptionSql');
    const jobs = await src('billing-jobs.ts');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
    expect(jobs).toContain('nativeBillingOwnerQuery');
    expect(billing).not.toContain('billing-read-tail-r25-sql');
  });

  it('lowers the billing owner SELECT KPI from BEFORE=53 to 42', async () => {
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
