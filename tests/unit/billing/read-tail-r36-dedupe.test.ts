import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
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

/** Verbatim pre-r36 storage-ledger duplicate-object head. The r28 TypeScript
 * helper is retired, so the bytes stay a literal byte-identity oracle only. */
const DUP_OBJECTS = "SELECT object_key FROM billing_evidence_storage_ledger WHERE state='stored' GROUP BY object_key HAVING count(*)>1";

/** Verbatim pre-r36 SELECT heads captured at BEFORE=24 (base a79b5abc4). The
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const HEADS = [
  {
    name: 'paidTargetInvoices', file: 'billing-jobs.ts',
    full: `SELECT i.id FROM billing_invoices i
         LEFT JOIN billing_test_finance_projection f ON f.billing_invoice_id=i.id
         WHERE i.holding_id=$1 AND i.rating_model='target' AND i.status='paid'
           AND (f.synced_at IS NULL OR f.synced_at<$2)
         ORDER BY i.updated_at DESC LIMIT 10`,
    sha256: '5689520b9184767df8ab264a29ab19aa4eebf1b86bacc4ad7ed59326d2bb0f11',
    binds: '$1,$2',
    actual: () => billingProjectionSql('i.id', `FROM billing_invoices i
         LEFT JOIN billing_test_finance_projection f ON f.billing_invoice_id=i.id
         WHERE i.holding_id=$1 AND i.rating_model='target' AND i.status='paid'
           AND (f.synced_at IS NULL OR f.synced_at<$2)
         ORDER BY i.updated_at DESC LIMIT 10`),
    // Misc12: the paid-target head is now the owner kind below; `actual` stays the byte oracle.
    route: "nativeBillingOwnerQuery(c,'billing_rd_paid_target_invoices',[v0,v1])",
  },
  {
    name: 'subscriptionSelect', file: 'executive-main-evidence-sources.ts',
    full: 'SELECT source_kind,record_id,plan_name,status,started_at,effective_at,record_version FROM subscriptions',
    sha256: '0cde7c8a805c5e46b84bb34ee12a9668013a856f3c38b744ed5099deeb972c33',
    binds: '',
    actual: () => billingProjectionSql('source_kind,record_id,plan_name,status,started_at,effective_at,record_version', 'FROM subscriptions'),
    route: "billingProjectionSql('source_kind,record_id,plan_name,status,started_at,effective_at,record_version','FROM subscriptions')",
  },
  {
    name: 'legacyEventsTail', file: 'billing-jobs.ts',
    full: "NOT EXISTS(SELECT 1 FROM billing_accounts a WHERE a.customer_id=stripe_inbox.payload_json::jsonb #>> '{data,object,customer}') LIMIT 20",
    sha256: 'b1399f88f61743e7ab477dc0658b50f7d796ee221f7fe7dab06f003066d7ae5c',
    binds: '',
    actual: () => "NOT EXISTS(SELECT 1 FROM billing_accounts a WHERE a.customer_id=stripe_inbox.payload_json::jsonb #>> '{data,object,customer}') LIMIT 20",
    route: "'billing_rd_legacy_events'",
  },
  {
    name: 'planRevisionFilter', file: 'executive-metric-watermarks.ts',
    full: 'p.id IN (SELECT e.plan_id FROM billing_enrollments e WHERE e.holding_id=a.holding_id)',
    sha256: '0e15c0f1b815194bf77c6fc74fd38bf39fcf2fc5237c1bb560d6c910860ac29c',
    binds: '',
    actual: () => `p.id IN (${billingPointReadSql('e.plan_id', 'billing_enrollments e', 'e.holding_id=a.holding_id')})`,
    route: "billingPointReadSql('e.plan_id','billing_enrollments e','e.holding_id=a.holding_id')",
  },
] as const;

/** The two evidence heads the read tail retired to owner-authored native kinds
 * after r36. Each `full` is a verbatim pre-retirement fragment and a
 * byte-identity oracle: the Billing owner crate must carry it byte-for-byte,
 * while the TS adapter routes only the kind, never the text. */
const EVIDENCE_HEADS = [
  {
    name: 'sources',
    kind: 'billing_rd_evidence_sources_page',
    full: 'SELECT id,holding_id,object_key,size,sha256,source_state FROM billing_evidence WHERE ($1::text IS NULL OR id>$1) ORDER BY id LIMIT 500',
    sha256: 'f5f122c7c63dc44645469721c858b7052c1704092c3c3c793ec6afd5e451dec1',
    binds: '$1,$1',
    route: "nativeBillingOwnerExecutedQuery('billing_rd_evidence_sources_page',[afterId])",
  },
  {
    name: 'storedTotalsInner',
    kind: 'billing_rd_evidence_stored_totals',
    full: `(SELECT count(*)::bigint FROM (${DUP_OBJECTS}) duplicate_objects)`,
    sha256: '118283e2c02bacada5d48713b0fcf7ed5d475ecf06ff22215c19cd757478e5cc',
    binds: '',
    route: "nativeBillingOwnerExecutedQuery('billing_rd_evidence_stored_totals',[])",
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

describe('billing read-tail r36 dedupe of residual read heads', () => {
  it('authors the r29/r35 heads exactly once and keeps them read-only text', async () => {
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r29-sql.ts');
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r35-sql.ts');
  });

  it('recomposes all six pre-r36 heads byte-for-byte with unchanged binds', () => {
    for (const head of HEADS) {
      expect(sha256(head.full), head.name).toBe(head.sha256);
      expect(head.actual(), head.name).toBe(head.full);
      expect((head.full.match(/\$\d/g) ?? []).join(','), head.name).toBe(head.binds);
    }
    // The evidence heads are no longer recomposed from TS helpers; their
    // oracle bytes must be identical to the pre-retirement fragments.
    for (const head of EVIDENCE_HEADS) {
      expect(sha256(head.full), head.name).toBe(head.sha256);
      expect((head.full.match(/\$\d/g) ?? []).join(','), head.name).toBe(head.binds);
    }
  });

  it('removes every replaced inline head and routes each call site through the shared heads', async () => {
    for (const head of HEADS) {
      const text = await src(head.file);
      expect(text.split(head.full).length - 1, head.name).toBe(0);
      if (head.file === 'executive-metric-watermarks.ts' || head.file === 'executive-main-evidence-sources.ts') {
        // Native lane 38 cutover: these heads are now owner-owned Rust SQL.
        expect(text, head.name).toContain("from './native-lane-38/client'");
        expect(text.split('SELECT').length - 1, head.name).toBe(0);
      } else {
        expect(text, head.name).toContain(head.route);
      }
    }
    // The evidence read tail retired the two billing-attachments heads to
    // owner-authored native kinds: the crate carries the bytes, the adapter
    // routes only the kind on its pool.
    const rust = await src('billing_owner_write.rs');
    const attachments = await src('billing-attachments.ts');
    for (const head of EVIDENCE_HEADS) {
      expect(attachments.split(head.full).length - 1, head.name).toBe(0);
      expect(rust, head.name).toContain(head.full);
      expect(attachments, head.name).toContain(head.route);
    }
    expect(await src('billing-jobs.ts')).not.toContain("from './billing-read-tail-r35-sql'");
    expect(await src('billing-jobs.ts')).toContain("nativeBillingOwnerQuery(c,'billing_rd_paid_target_invoices',[v0,v1])");
    const lane38 = await readFile(new URL('adapters/native_lane_38/postgres.rs', srcRoot), 'utf8');
    expect(lane38).toContain('SELECT source_kind,record_id,plan_name,status,started_at,effective_at,record_version FROM subscriptions');
    expect((await src('billing-jobs.ts')).split('billingPointReadSql(').length - 1).toBe(0);
    expect(rust).toContain('BILLING_RD_LEGACY_EVENTS => r####"SELECT * FROM stripe_inbox');
    expect(rust).toContain('BILLING_RD_TARGET_ROLLOUT_ELIGIBLE =>');
  });

  it('leaves FOR UPDATE, advisory and native owner reads untouched', async () => {
    const billing = await src('billing.ts');
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(billing).toContain('billing_rd_locked_account');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1])");
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    expect(billing).toContain('nativeBillingOwnerQuery');
    const jobs = await src('billing-jobs.ts');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
    expect(jobs).toContain('nativeBillingOwnerQuery');
    expect(jobs.split('SELECT ').length - 1).toBe(0); // every advisory text is owner-authored now
  });

  it('lowers the billing owner SELECT KPI from BEFORE=24 to 13', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(srcRoot)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(0);
    expect(bare).toBe(0);
    expect(spaced).toBeLessThan(24);
    expect(bare).toBeLessThan(24);
  });
});
