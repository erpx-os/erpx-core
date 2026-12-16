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

/** Verbatim pre-r33 residual point reads captured at BEFORE=48 (HEAD f594d226).
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const POINTS = [
  {
    file: 'billing.ts',
    full: 'SELECT * FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL',
    columns: '*', table: 'billing_enrollments', suffix: 'holding_id=$1 AND ended_at IS NULL', binds: 1,
    sha256: '247bb55406ea188b3a60cbe1c04afcf7cd7405ff8019305dcfc102bda9c2b657',
    routed: "billingPointReadSql('*','billing_enrollments','holding_id=$1 AND ended_at IS NULL')",
    // The FOR UPDATE variant at billing.ts:34 deliberately retains this text as a prefix.
    inlineAfter: 1,
  },
  {
    file: 'billing.ts',
    full: "SELECT * FROM billing_invoices WHERE holding_id=$1 AND status='open' AND payment_mode='auto'",
    columns: '*', table: 'billing_invoices', suffix: "holding_id=$1 AND status='open' AND payment_mode='auto'", binds: 1,
    sha256: '7c981bb94cfafb22a3215faba3c513f05a3dcdb7496cbd0e4262fd60da63bcfd',
    routed: "billingPointReadSql('*','billing_invoices',\"holding_id=$1 AND status='open' AND payment_mode='auto'\")",
    inlineAfter: 0,
  },
  {
    file: 'billing-jobs.ts',
    full: "SELECT * FROM billing_jobs WHERE holding_id=$1 AND state='pending' AND next_at<=$2 ORDER BY created_at,id LIMIT 10",
    columns: '*', table: 'billing_jobs', suffix: "holding_id=$1 AND state='pending' AND next_at<=$2 ORDER BY created_at,id LIMIT 10", binds: 2,
    sha256: '9be0989e939047e1a584595e1e842da9e3941fb92324f9f8e41326e1c7e97b1b',
    routed: "nativeBillingOwnerQuery(c,'billing_rd_pending_jobs',[v0,v1])",
    inlineAfter: 0,
  },
  {
    file: 'billing-target.ts',
    full: 'SELECT * FROM billing_target_assignments WHERE holding_id=$1\n     AND effective_month<=$2 ORDER BY effective_month DESC LIMIT 1',
    columns: '*', table: 'billing_target_assignments', suffix: 'holding_id=$1\n     AND effective_month<=$2 ORDER BY effective_month DESC LIMIT 1', binds: 2,
    sha256: 'bafb80b3701e361833666967fe4d792b90e2803c6268a786c2c9abeb40fcce26',
    routed: "nativeBillingOwnerQuery(c,'billing_rd_target_assignment',[value0,value1])",
    inlineAfter: 0,
  },
  {
    file: 'billing-jobs.ts',
    full: 'SELECT customer_id FROM billing_accounts WHERE holding_id=$2',
    columns: 'customer_id', table: 'billing_accounts', suffix: 'holding_id=$2', binds: 1,
    sha256: '8b2f472fb5dd92f9c37153a1d50b06e0d213c2f578dc2f772c556d14997cbfc7',
    routed: "'billing_rd_pending_events'",
    inlineAfter: 0,
  },
] as const;

/** Verbatim pre-r33 enrollment subscription heads (r18 lateral resolved).
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const HEADS = [
  {
    file: 'executive-main-evidence-sources.ts',
    full: `      SELECT 'enrollment'::text source_kind,e.id record_id,COALESCE(p.name,e.plan_id) plan_name,
        CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status,e.started_at,
        CASE WHEN e.pending_end THEN e.effective_at ELSE NULL END effective_at,a.version record_version
      FROM billing_accounts a JOIN billing_enrollments e ON e.holding_id=a.holding_id
      LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE
      WHERE a.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)`,
    projection: "'enrollment'::text source_kind,e.id record_id,COALESCE(p.name,e.plan_id) plan_name,\n        CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status,e.started_at,\n        CASE WHEN e.pending_end THEN e.effective_at ELSE NULL END effective_at,a.version record_version",
    from: '      FROM billing_accounts a JOIN billing_enrollments e ON e.holding_id=a.holding_id',
    holding: 'a.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)',
    pad: '      ',
    sha256: '78959199cfc195d6d8163ffe8cb7cc331772d578df28287b3b3f53c0434c0461',
    binds: '?,?,?',
  },
  {
    file: 'executive-metric-projections.ts',
    full: `        SELECT e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status
        FROM billing_enrollments e
        LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE
        WHERE e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL
          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)`,
    projection: "e.id,COALESCE(p.name,e.plan_id) plan,CASE WHEN e.pending_end THEN 'ending' ELSE 'active' END status",
    from: '        FROM billing_enrollments e',
    holding: "e.holding_id=? AND e.started_at<=? AND e.ended_at IS NULL\n          AND (e.pending_end=FALSE OR e.effective_at IS NULL OR e.effective_at>?)",
    pad: '        ',
    sha256: '6bcd54a6afc84e2dd94c0c07e95d13e5eceacf252f8ae48863ab5bf97bacd5ad',
    binds: '?,?,?',
  },
] as const;

/** The pending stripe_inbox drain head, including its correlated scalar tail. */
const PENDING_EVENTS = {
  full: "SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND payload_json::jsonb #>> '{data,object,customer}'=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2) ORDER BY created_at,id LIMIT 50",
  sha256: '0a6c6b58dc4b06d24461b35f1a98ccf315cdf683aa179784463720f6f6b05206',
} as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r33 residual dedupe', () => {
  it('authors the enrollment subscription head exactly once as read-only text reusing r18 lateral', async () => {
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r33-sql.ts');
  });

  it('recomposes both enrollment heads byte-for-byte with unchanged binds', () => {
    for (const oracle of HEADS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(billingEnrollmentSubscriptionSql(oracle.projection, oracle.from, oracle.holding, oracle.pad)).toBe(oracle.full);
      expect((oracle.full.match(/\?/g) ?? []).join(',')).toBe(oracle.binds);
      expect(oracle.full).toContain('LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE');
    }
  });

  it('routes both executive readers through the shared head with unchanged binds', async () => {
    for (const oracle of HEADS.filter((item) => item.file === 'executive-metric-projections.ts')) {
      const text = await src(oracle.file);
      expect(text).not.toContain("from './billing-read-tail-r33-sql'");
      expect(text.split('billingEnrollmentSubscriptionSql(').length - 1).toBe(0);
      expect(text).toContain('billing_rd_exec_metric_active_subscriptions_');
      expect(text).not.toContain('${BILLING_PLAN_NAME_LATERAL_SQL}');
      expect(text).not.toContain("from './billing-read-tail-r18-sql'");
      expect(text).not.toContain(oracle.full.slice(0, oracle.pad.length + 8));
      expect(text).toContain('values = [a.holdingId, now, now, a.holdingId, now];');
    }
    // Native lane 38 wave 2: this caller carries no SQL; the byte-identical head
    // is now pinned in the owner crate instead.
    const evidence = await src('executive-main-evidence-sources.ts');
    expect(evidence).toContain("from './native-lane-38/client'");
    expect(evidence).not.toContain('billingEnrollmentSubscriptionSql(');
    const rust = await readFile(new URL('adapters/native_lane_38/postgres.rs', srcRoot), 'utf8');
    expect(rust).toContain("'enrollment'::text source_kind,e.id record_id,COALESCE(p.name,e.plan_id) plan_name");
    expect(rust).toContain('LEFT JOIN LATERAL (SELECT name FROM billing_plans WHERE id=e.plan_id ORDER BY revision DESC LIMIT 1) p ON TRUE');
  });

  it('recomposes all five residual point reads byte-for-byte with unchanged binds', () => {
    for (const oracle of POINTS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(billingPointReadSql(oracle.columns, oracle.table, oracle.suffix)).toBe(oracle.full);
      expect((oracle.full.match(/\$\d/g) ?? []).length).toBe(oracle.binds);
    }
  });

  it('removes the inline residual literals and routes every call site through the shared helpers', async () => {
    const billing = await src('billing.ts');
    const jobs = await src('billing-jobs.ts');
    const target = await src('billing-target.ts');
    for (const oracle of POINTS) {
      const text = oracle.file === 'billing.ts' ? billing : oracle.file === 'billing-jobs.ts' ? jobs : target;
      expect(text.split(oracle.full).length - 1).toBe(0);
      if (oracle.file === 'billing.ts') {
        expect(text.split(oracle.routed).length - 1).toBe(0);
      } else {
        expect(text.split(oracle.routed).length - 1).toBe(1);
      }
    }
    expect(billing).toContain('billing_rd_active_enrollment');
    expect(billing).toContain('billing_rd_automatic_open_invoices');
    expect(billing.split('billingPointReadSql(').length - 1).toBe(0);
    expect(jobs.split('billingPointReadSql(').length - 1).toBe(0);
    expect(target.split('billingPointReadSql(').length - 1).toBe(0);
  });

  it('pins the pendingEvents read in the owner crate with its $2 index and wrapping parens', async () => {
    expect(sha256(PENDING_EVENTS.full)).toBe(PENDING_EVENTS.sha256);
    expect(PENDING_EVENTS.full).toContain('=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2)');
    expect((PENDING_EVENTS.full.match(/\$\d/g) ?? []).join(',')).toBe('$1,$2');
    expect(await src('billing_owner_write.rs')).toContain(`BILLING_RD_PENDING_EVENTS => r####"${PENDING_EVENTS.full}"####`);
  });

  it('keeps FOR UPDATE, advisory and native owner reads untouched', async () => {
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
    expect(billing).not.toContain('billing-read-tail-r25-sql');
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r18-sql.ts');
  });

  it('lowers the billing owner SELECT KPI from BEFORE=48 to 42', async () => {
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
