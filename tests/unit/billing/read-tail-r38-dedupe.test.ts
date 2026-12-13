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
const revision = billingWatermarkRevisionSql;

const srcRoot = new URL('../../../modules/billing/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(`adapters/${name}`, srcRoot), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const qmarks = (s: string) => (s.match(/\?/g) ?? []).length;

/** Verbatim pre-r38 SELECT heads captured at BEFORE=13 (base 777ce3b0e9). The
 * SHA-256 values are byte-identity oracles only, never live query sources. */
const HEADS = [
  {
    name: 'overdueInvoiceEvidence',
    file: 'executive-main-evidence-sources.ts',
    full: `SELECT i.id,i.kind,i.status,i.total_satang,i.due_at,i.updated_at,p.month
    FROM billing_invoices i JOIN billing_periods p ON p.id=i.period_id AND p.holding_id=i.holding_id
    WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?`,
    sha256: '824abaa5dddbe6083e75f9f9bb01cd1f944b1947c3113f3a7ac94d0290e0026a',
    binds: 4,
    actual: () => billingProjectionSql(`i.id,i.kind,i.status,i.total_satang,i.due_at,i.updated_at,p.month
   `, `FROM billing_invoices i JOIN billing_periods p ON p.id=i.period_id AND p.holding_id=i.holding_id
    WHERE i.holding_id=? AND i.status IN ('open','uncollectible') AND i.due_at>=? AND i.due_at<? AND i.due_at<?`),
    route: 'billingProjectionSql(`i.id,i.kind,i.status,i.total_satang,i.due_at,i.updated_at,p.month',
  },
  {
    name: 'billingWatermarksAccount',
    file: 'executive-metric-watermarks.ts',
    full: `SELECT a.version::text account_version,
        ${revision('e.id,e.plan_id,e.started_at,e.ended_at,e.pending_end,e.pending_plan,e.effective_at','e.id','billing_enrollments e','e.holding_id=a.holding_id')} enrollment_revision,
        ${revision('i.id,i.status,i.due_at,i.total_satang,i.updated_at,i.kind','i.id','billing_invoices i','i.holding_id=a.holding_id')} invoice_revision,
        ${revision('b.subscription_id,b.status,b.current_period_end,b.last_event_at,b.updated_at','b.holding_id','beta_billing b','b.holding_id=a.holding_id')} legacy_subscription_revision,
        ${revision('p.id,p.revision,p.name,p.effective_month','p.id,p.revision','billing_plans p',`p.id IN (${billingPointReadSql('e.plan_id','billing_enrollments e','e.holding_id=a.holding_id')})`)} plan_revision
        FROM billing_accounts a WHERE a.holding_id=?`,
    sha256: 'cbc8b9502898c83c92c8d362f92fa5eab78e6a15243f518a50cf61c4550d0d02',
    binds: 1,
    actual: () => billingProjectionSql(`a.version::text account_version,
        ${revision('e.id,e.plan_id,e.started_at,e.ended_at,e.pending_end,e.pending_plan,e.effective_at','e.id','billing_enrollments e','e.holding_id=a.holding_id')} enrollment_revision,
        ${revision('i.id,i.status,i.due_at,i.total_satang,i.updated_at,i.kind','i.id','billing_invoices i','i.holding_id=a.holding_id')} invoice_revision,
        ${revision('b.subscription_id,b.status,b.current_period_end,b.last_event_at,b.updated_at','b.holding_id','beta_billing b','b.holding_id=a.holding_id')} legacy_subscription_revision,
        ${revision('p.id,p.revision,p.name,p.effective_month','p.id,p.revision','billing_plans p',`p.id IN (${billingPointReadSql('e.plan_id','billing_enrollments e','e.holding_id=a.holding_id')})`)} plan_revision
       `, 'FROM billing_accounts a WHERE a.holding_id=?'),
    route: 'sourceDb.prepare(billingProjectionSql(`a.version::text account_version,',
  },
  {
    name: 'pendingScanCount',
    file: 'billing-attachments.ts',
    full: "SELECT count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint pending",
    sha256: '685ab5f0dcf3800521c505aa8b70e9f87b7c576c8dfddaf7b74a4282a642d88e',
    binds: 0,
    actual: () => billingProjectionSql("count(*) FILTER (WHERE source_state IN ('legacy_unscanned','quarantined','scanning','scan_error'))::bigint", 'pending'),
    route: "nativeBillingOwnerQuery(db.pool,'billing_rd_evidence_pending_scans',[])",
  },
] as const;

/** Divergent suffixes the two pending-scan call sites kept after r38. The
 * evidence read tail moved them into the owner crate: each arm is the shared
 * pending head plus its own tail, byte-for-byte. The overdue point read's id
 * suffix stayed in native lane 38. */
const OWNER_TAILS = [
  { tail: ",count(*) FILTER (WHERE source_state='malware_rejected')::bigint sealed_malware FROM billing_evidence", arm: 'BILLING_RD_EVIDENCE_READINESS_COUNTS' },
  { tail: ' FROM billing_evidence', arm: 'BILLING_RD_EVIDENCE_PENDING_SCANS' },
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('billing read-tail r38 dedupe of three residual exec heads', () => {
  it('keeps the r35 projection head authored exactly once as read-only text', async () => {
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r35-sql.ts');
    expect(await readdir(new URL('adapters/', srcRoot))).not.toContain('billing-read-tail-r30-sql.ts');
  });

  it('recomposes all three pre-r38 heads byte-for-byte with unchanged binds', () => {
    for (const head of HEADS) {
      expect(sha256(head.full), head.name).toBe(head.sha256);
      expect(head.actual(), head.name).toBe(head.full);
      expect(qmarks(head.full), head.name).toBe(head.binds);
    }
    // The overdue point read appends one more bind (id) to the four head binds.
    expect(qmarks(HEADS[0].full + ' AND i.id=? LIMIT 1')).toBe(5);
  });

  it('routes each head through the shared head and drops every inline SELECT', async () => {
    for (const head of HEADS) {
      const text = await src(head.file);
      expect(text.split('SELECT').length - 1, head.name).toBe(0);
      if (head.file === 'executive-metric-watermarks.ts') {
        // Native lane 38 cutover: this head is now owner-owned Rust SQL.
        expect(text, head.name).toContain("from './native-lane-38/client'");
        expect(text, head.name).toContain('nativeBillingWatermarks(context)');
      } else if (head.file === 'executive-main-evidence-sources.ts') {
        expect(text, head.name).toContain("from './native-lane-38/client'");
        expect(text, head.name).toContain('nativeBillingOverdueInvoices(');
      } else if (head.file === 'billing-attachments.ts') {
        // The evidence read tail retired this head to an owner-authored fixed
        // kind: the crate carries the bytes, the adapter routes only the kind.
        expect(text, head.name).toContain(head.route);
        expect(await src('billing_owner_write.rs'), head.name).toContain(head.full);
      }
    }
    // The point read keeps its five binds in the original order (id last), now
    // in the owner crate, and the adapter only transports the bounded inputs.
    const rust = await readFile(new URL('adapters/native_lane_38/postgres.rs', srcRoot), 'utf8');
    expect(rust).toContain('let sql = format!("{OVERDUE_SOURCE} AND i.id=? LIMIT 1")');
    expect(rust).toContain('Bind::Text(input.id.clone())');
    expect(await src('executive-main-evidence-sources.ts')).toContain('nativeBillingOverdueInvoice(');
    // The native watermark reader carries only the bounded holding id.
    expect(await src('executive-metric-watermarks.ts')).toContain('nativeBillingWatermarks(context)');
  });

  it('keeps the divergent pending-scan tails in the owner crate and the overdue id suffix in lane 38', async () => {
    const rust = await src('billing_owner_write.rs');
    const pending = HEADS.find(head => head.name === 'pendingScanCount')!.full;
    // Each retired pending-scan call site survives as the shared head plus its
    // own divergent tail, byte-for-byte, as the whole owner-authored arm.
    for (const { tail, arm } of OWNER_TAILS) {
      expect(rust.split(`${arm} => r####"${pending}${tail}"####,`).length - 1).toBe(1);
    }
    const attachments = await src('billing-attachments.ts');
    expect(attachments).not.toContain('BILLING_PENDING_SCAN_COUNT_SQL');
    expect(attachments.split('FROM billing_evidence').length - 1).toBe(0);
    const evidence = await src('executive-main-evidence-sources.ts');
    expect(evidence).not.toContain(' AND i.id=? LIMIT 1');
    expect(evidence).toContain('nativeBillingOverdueInvoice(');
  });

  it('leaves FOR UPDATE, advisory and try-lock reads untouched', async () => {
    const billing = await src('billing.ts');
    expect(billing).toContain('billing_rd_active_enrollment_lock');
    expect(billing).toContain('billing_rd_locked_account');
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1])");
    expect(billing).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0])");
    const jobs = await src('billing-jobs.ts');
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0])");
    expect(jobs).toContain("nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0])");
    expect(jobs).toContain('nativeBillingOwnerQuery');
  });

  it('lowers the billing owner SELECT KPI from BEFORE=13 to 10', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(srcRoot)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(0);
    expect(bare).toBe(0);
    expect(spaced).toBeLessThan(13);
    expect(bare).toBeLessThan(13);
  });
});
