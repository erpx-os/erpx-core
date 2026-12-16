import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const src = (rs: string) => readFile(new URL(`../../../modules/billing/server/src/${rs}`, import.meta.url), 'utf8');

async function tsFiles(): Promise<string[]> {
  const found: string[] = [];
  const walk = async (path: string) => {
    for (const entry of await readdir(new URL(`../../../modules/billing/server/src/${path}`, import.meta.url), { withFileTypes: true })) {
      const child = `${path}${entry.name}`;
      if (entry.isDirectory()) await walk(`${child}/`);
      else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(child);
    }
  };
  await walk('');
  return found;
}

/** Top-level element count of a TS array literal body (strings stripped first). */
function countValues(body: string): number {
  const stripped = body
    .replace(/'(?:\\.|[^'\\])*'/g, "''")
    .replace(/"(?:\\.|[^"\\])*"/g, '""')
    .replace(/`(?:\\.|[^`\\])*`/g, '``');
  if (!stripped.trim()) return 0;
  let depth = 0;
  let commas = 0;
  for (const ch of stripped) {
    if (ch === '(' || ch === '[' || ch === '{') depth++;
    else if (ch === ')' || ch === ']' || ch === '}') depth--;
    else if (ch === ',' && depth === 0) commas++;
  }
  return commas + 1;
}

function placeholders(sql: string): number {
  const dollars = [...sql.matchAll(/\$(\d+)/g)].map((m) => Number(m[1]));
  if (dollars.length) return Math.max(...dollars);
  return (sql.match(/\?/g) ?? []).length;
}

/** Owner kind -> SQL text, from the domain const registry + adapter arms. */
async function ownerSql(): Promise<{ kinds: Set<string>; sqlByKind: Map<string, string> }> {
  const domain = await src('domain/billing_owner_write.rs');
  const adapter = await src('adapters/billing_owner_write.rs');
  const nameByKind = new Map<string, string>();
  for (const m of domain.matchAll(/pub const ([A-Z_]+): &str = "([^"]+)"/g)) nameByKind.set(m[2], m[1]);
  const listed = new Set<string>();
  const listBlock = domain.match(/OWNER_WRITE_KINDS: &\[&str\] = &\[([\s\S]*?)\];/)?.[1] ?? '';
  for (const name of listBlock.matchAll(/([A-Z_]+),/g)) {
    const kind = [...nameByKind].find(([, n]) => n === name[1])?.[0];
    if (kind) listed.add(kind);
  }
  const constSql = new Map<string, string>();
  for (const m of adapter.matchAll(/const ([A-Z_]+): &str = r####"([\s\S]*?)"####;/g)) constSql.set(m[1], m[2]);
  const sqlByKind = new Map<string, string>();
  for (const m of adapter.matchAll(/([A-Z_]+) => r####"([\s\S]*?)"####/g)) {
    const kind = [...nameByKind].find(([, n]) => n === m[1])?.[0];
    if (kind) sqlByKind.set(kind, m[2]);
  }
  for (const m of adapter.matchAll(/([A-Z_]+) => ([A-Z_]+_SQL),/g)) {
    const kind = [...nameByKind].find(([, n]) => n === m[1])?.[0];
    const sql = constSql.get(m[2]);
    if (kind && sql) sqlByKind.set(kind, sql);
  }
  return { kinds: listed, sqlByKind };
}

describe('billing residual writers: TS owner kinds parity with the Rust allow-list', () => {
  it('routes every nativeBillingOwnerQuery/Bind kind through a registered Rust kind with matching arity', async () => {
    const { kinds, sqlByKind } = await ownerSql();
    expect(kinds.size).toBeGreaterThan(0);
    const calls: { kind: string; arity: number; file: string }[] = [];
    for (const file of await tsFiles()) {
      const text = await src(file);
      for (const m of text.matchAll(/nativeBillingOwner(?:Query|Bind)\([^,]+,\s*(?:'([^']+)'|"([^"]+)")\s*,\s*\[([\s\S]*?)\]\s*[,)]/g)) {
        calls.push({ kind: m[1] ?? m[2]!, arity: countValues(m[3]!), file });
      }
    }
    expect(calls.length).toBeGreaterThan(100);
    for (const call of calls) {
      expect(kinds.has(call.kind), `${call.kind} in ${call.file}`).toBe(true);
      const sql = sqlByKind.get(call.kind);
      expect(sql, `${call.kind} has owner SQL`).toBeDefined();
      expect(placeholders(sql!), `${call.kind} arity in ${call.file}`).toBe(call.arity);
    }
  });

  it('binds the executive metric kinds with the retired value order', async () => {
    const { kinds, sqlByKind } = await ownerSql();
    const projections = await src('adapters/executive-metric-projections.ts');
    const metricKinds = [...projections.matchAll(/'(billing_rd_exec_metric_[a-z_]+)'/g)].map((m) => m[1]!);
    expect(new Set(metricKinds).size).toBe(6);
    for (const kind of new Set(metricKinds)) {
      expect(kinds.has(kind), kind).toBe(true);
      const sql = sqlByKind.get(kind);
      expect(sql, `${kind} has owner SQL`).toBeDefined();
    }
    // Lane-38 cutover: the projections adapter dispatches through the
    // native lane-38 client; the lane-38 postgres adapter binds the kinds
    // through the owner statement. No TS statement planning remains.
    expect(projections).toContain('nativeBillingExecutiveMetricProjection(context, rawInput)');
    const lane38 = await src('adapters/native_lane_38/postgres.rs');
    expect(lane38).toContain('billing_owner_statement');
    // Per-branch bind arity must match the SQL placeholder count, parsed from
    // the actual `values = [...]` assignments (not derived from the kind name):
    // active-subscriptions binds [holdingId, now, now, holdingId, now] (5);
    // overdue-invoices binds [holdingId, from, to+1d, now] (4).
    const binds = [...projections.matchAll(/values = \[([\s\S]*?)\];/g)].map((m) => countValues(m[1]!));
    expect(binds).toEqual([5, 4]);
    // Every breakdown branch of each metric shares its metric's bind arity.
    for (const suffix of ['status', 'plan', 'default']) {
      expect(placeholders(sqlByKind.get(`billing_rd_exec_metric_active_subscriptions_${suffix}`)!), suffix).toBe(binds[0]);
    }
    for (const suffix of ['month', 'status', 'default']) {
      expect(placeholders(sqlByKind.get(`billing_rd_exec_metric_overdue_invoices_${suffix}`)!), suffix).toBe(binds[1]);
    }
  });

  it('binds the beta-billing first() kinds with matching arity', async () => {
    const { kinds, sqlByKind } = await ownerSql();
    const beta = await src('adapters/beta-billing.ts');
    // `first(kind, values)` forwards to nativeBillingOwnerBind(db, kind, values),
    // so its literal kinds must satisfy the same registry + arity contract.
    const calls = [...beta.matchAll(/first(?:<[\s\S]*?>)?\('([^']+)',\s*\[([\s\S]*?)\]\s*\)/g)]
      .map((m) => ({ kind: m[1]!, arity: countValues(m[2]!) }));
    expect(calls.map((c) => c.kind).sort()).toEqual(['beta_customer', 'beta_inbox_state', 'beta_legacy_customer']);
    for (const call of calls) {
      expect(kinds.has(call.kind), call.kind).toBe(true);
      const sql = sqlByKind.get(call.kind);
      expect(sql, `${call.kind} has owner SQL`).toBeDefined();
      expect(placeholders(sql!), `${call.kind} arity`).toBe(call.arity);
    }
  });

  it('authors the fixed platform accounts read byte-identically in the Rust owner kind', async () => {
    // Pre-r24 oracle: the statement platform billingHoldingFacts.platformAccounts()
    // composed from the holdingBindingsSql shape + billing accounts projection.
    const BEFORE =
      'SELECT h.holding_id,h.slug,h.display_name,a.version,a.payment_mode FROM holding_bindings h LEFT JOIN (SELECT "holding_id","version","payment_mode" FROM billing_accounts) a ON a.holding_id=h.holding_id WHERE h.holding_id <> \'h003\' ORDER BY h.display_name';
    const { kinds, sqlByKind } = await ownerSql();
    expect(kinds.has('billing_rd_platform_accounts')).toBe(true);
    expect(sqlByKind.get('billing_rd_platform_accounts')).toBe(BEFORE);
    expect(placeholders(BEFORE)).toBe(0);
    const domain = await src('domain/billing_owner_write.rs');
    const fixed = domain.match(/FIXED_STATEMENT_KINDS: &\[&str\] = &\[([\s\S]*?)\];/)?.[1] ?? '';
    expect(fixed).toContain('BILLING_RD_PLATFORM_ACCOUNTS,');
    const api = await src('adapters/billing-api.ts');
    expect(api).toContain("nativeBillingOwnerQuery(database().pool,'billing_rd_platform_accounts',[])");
    expect(api).not.toContain('billingHoldingFacts(database().pool).platformAccounts()');
    const presentation = await src('adapters/billing-presentation.ts');
    expect(presentation).toContain("nativeBillingOwnerQuery(db.pool, 'billing_rd_platform_accounts', [])");
    expect(presentation).not.toContain('billingHoldingFacts');
  });

  it('pins the approved-target-period read to its lowercase Rust kind', async () => {
    const billing = await src('adapters/billing.ts');
    expect(billing).toContain("approvedTargetPeriod:(value0,value1)=>nativeBillingOwnerQuery(c, 'approved_rated_period', [value0,value1])");
    expect(billing).not.toContain("'APPROVED_RATED_PERIOD'");
    const { sqlByKind } = await ownerSql();
    expect(sqlByKind.get('approved_rated_period')).toBe(
      "SELECT 1 FROM billing_target_rated_periods WHERE holding_id=$1 AND month=$2 AND state='approved'",
    );
  });

  // The TS writers for these kinds were already cut to native owner commands
  // (target provider/evidence commands, retry job, forecast read, native
  // evidence-scan drain); the owner-write kind duplicates were dead registry
  // entries with no TS or Rust transport caller. Retirement removes them
  // fail-closed.
  const retiredKinds: [string, string][] = [
    ['available_evidence', 'AVAILABLE_EVIDENCE'],
    ['billing_rd_successful_platform_meter', 'BILLING_RD_SUCCESSFUL_PLATFORM_METER'],
    ['forecast_current_price', 'FORECAST_CURRENT_PRICE'],
    ['forecast_future_price', 'FORECAST_FUTURE_PRICE'],
    ['forecast_retained_storage_totals', 'FORECAST_RETAINED_STORAGE_TOTALS'],
    ['record_capacity_review', 'RECORD_CAPACITY_REVIEW'],
    ['record_operating_cost', 'RECORD_OPERATING_COST'],
    ['record_provider_cost', 'RECORD_PROVIDER_COST'],
    ['record_provider_statement', 'RECORD_PROVIDER_STATEMENT'],
    ['record_rollout_approval', 'RECORD_ROLLOUT_APPROVAL'],
    ['record_target_extra', 'RECORD_TARGET_EXTRA'],
    ['retry_job', 'RETRY_JOB'],
    ['retry_legacy_event', 'RETRY_LEGACY_EVENT'],
    ['scan_claim', 'SCAN_CLAIM'],
    ['scan_clean_attempt', 'SCAN_CLEAN_ATTEMPT'],
    ['scan_clean_event', 'SCAN_CLEAN_EVENT'],
    ['scan_clean_evidence', 'SCAN_CLEAN_EVIDENCE'],
    ['scan_error_attempt', 'SCAN_ERROR_ATTEMPT'],
    ['scan_error_event', 'SCAN_ERROR_EVENT'],
    ['scan_error_evidence', 'SCAN_ERROR_EVIDENCE'],
    ['scan_infected_attempt', 'SCAN_INFECTED_ATTEMPT'],
    ['scan_infected_event', 'SCAN_INFECTED_EVENT'],
    ['scan_infected_evidence', 'SCAN_INFECTED_EVIDENCE'],
    ['scan_mark_scanning', 'SCAN_MARK_SCANNING'],
    ['scan_retry_attempt', 'SCAN_RETRY_ATTEMPT'],
    ['scan_source', 'SCAN_SOURCE'],
    ['assign_target_price', 'ASSIGN_TARGET_PRICE'],
    ['billing_account_exists', 'BILLING_ACCOUNT_EXISTS'],
    ['billing_rd_approved_rollout', 'BILLING_RD_APPROVED_ROLLOUT'],
    ['billing_rd_latest_plan_revision', 'BILLING_RD_LATEST_PLAN_REVISION'],
    ['billing_rd_plan_revision_lock', 'BILLING_RD_PLAN_REVISION_LOCK'],
    ['billing_rd_sandbox_holding', 'BILLING_RD_SANDBOX_HOLDING'],
    ['current_target_price', 'CURRENT_TARGET_PRICE'],
    ['evidence_existing_read', 'EVIDENCE_EXISTING_READ'],
    ['evidence_event_quarantined', 'EVIDENCE_EVENT_QUARANTINED'],
    ['evidence_retain', 'EVIDENCE_RETAIN'],
    ['evidence_scan_attempt', 'EVIDENCE_SCAN_ATTEMPT'],
    ['evidence_scoped_read', 'EVIDENCE_SCOPED_READ'],
    ['evidence_storage_ledger', 'EVIDENCE_STORAGE_LEDGER'],
    ['forecast_usage_snapshot', 'FORECAST_USAGE_SNAPSHOT'],
    ['insert_plan_revision', 'INSERT_PLAN_REVISION'],
    ['schedule_enrollment_change', 'SCHEDULE_ENROLLMENT_CHANGE'],
    ['target_rollout_available_operating_costs', 'TARGET_ROLLOUT_AVAILABLE_OPERATING_COSTS'],
    ['target_rollout_capacity_review', 'TARGET_ROLLOUT_CAPACITY_REVIEW'],
    ['target_rollout_effective_price', 'TARGET_ROLLOUT_EFFECTIVE_PRICE'],
    ['target_rollout_rated_shadow_period', 'TARGET_ROLLOUT_RATED_SHADOW_PERIOD'],
  ];

  it('registers no dead owner kind: every allow-listed kind is TS-called', async () => {
    const { kinds, sqlByKind } = await ownerSql();
    for (const kind of kinds) expect(sqlByKind.get(kind), `${kind} has owner SQL`).toBeDefined();
    const called = new Set<string>();
    for (const file of await tsFiles()) {
      const text = await src(file);
      for (const m of text.matchAll(/nativeBillingOwner(?:Query|Bind)\([^,]+,\s*(?:'([^']+)'|"([^"]+)")/g)) {
        called.add(m[1] ?? m[2]!);
      }
    }
    // Variable dispatch: executive metrics pass `kind` through
    // nativeBillingOwnerStatement; beta-billing passes it through first().
    const projections = await src('adapters/executive-metric-projections.ts');
    for (const m of projections.matchAll(/'(billing_rd_exec_metric_[a-z_]+)'/g)) called.add(m[1]!);
    const beta = await src('adapters/beta-billing.ts');
    for (const m of beta.matchAll(/first(?:<[\s\S]*?>)?\('([^']+)'/g)) called.add(m[1]!);
    // Pass-2: the TS app-finance wrapper was retired (no prod importer); the
    // kind and SQL stay Rust-owned and are pinned in the finance read-tail test.
    // The scan kinds were retired with the prior pass: the native scan
    // backend owns the drain SQL directly, with no owner-write transport.
    const rustOnlyKinds = new Set(['app_finance_projection']);
    expect([...kinds].filter((kind) => !rustOnlyKinds.has(kind)).sort(), 'registered but never TS-called').toEqual([...called].sort());
  });

  it('retires the native-command-owned kinds from the owner registry', async () => {
    const domain = await src('domain/billing_owner_write.rs');
    const adapter = await src('adapters/billing_owner_write.rs');
    for (const [kind, constant] of retiredKinds) {
      expect(domain, kind).not.toContain(`"${kind}"`);
      // Exact definitions, not substring: live JOBS_RETRY_LEGACY_EVENT
      // contains the retired RETRY_LEGACY_EVENT name.
      expect(domain, constant).not.toContain(`pub const ${constant}:`);
      expect(adapter, constant).not.toContain(`        ${constant} =>`);
    }
    // No TS caller may resurrect a retired kind. Exact-quoted: the live
    // 'jobs_retry_legacy_event' contains the retired 'retry_legacy_event'.
    for (const file of await tsFiles()) {
      const text = await src(file);
      for (const [kind] of retiredKinds) {
        expect(text, `${kind} in ${file}`).not.toContain(`'${kind}'`);
        expect(text, `${kind} in ${file}`).not.toContain(`"${kind}"`);
      }
    }
    // The native owner commands that superseded the dead kinds still own
    // the same tables and predicates.
    const provider = await src('adapters/target_provider_command.rs');
    expect(provider).toContain('INSERT INTO billing_target_provider_costs');
    expect(provider).toContain('INSERT INTO billing_target_statements');
    expect(provider).toContain("request_status='succeeded'");
    expect(provider).toContain("source_state='available'");
    const evidence = await src('adapters/target_evidence_command.rs');
    expect(evidence).toContain('INSERT INTO billing_target_operating_costs');
    expect(evidence).toContain('INSERT INTO billing_target_capacity_reviews');
    expect(evidence).toContain('INSERT INTO billing_target_extras');
    expect(evidence).toContain('INSERT INTO billing_target_rollout_approvals');
    const retry = await src('adapters/retry_job.rs');
    expect(retry).toContain("UPDATE billing_jobs SET state='pending',next_at=$2 WHERE id=$1");
    expect(retry).toContain('UPDATE stripe_inbox SET next_at=$2 WHERE id=$1');
    const forecast = await src('adapters/forecast_read.rs');
    expect(forecast).toContain('effective_month<=$1 ORDER BY effective_month DESC,id DESC LIMIT 1');
    expect(forecast).toContain('effective_month>$1 ORDER BY effective_month ASC,id ASC LIMIT 1');
    expect(forecast).toContain('active_original_bytes');
    const scan = await src('adapters/evidence_scan_postgres.rs');
    expect(scan).toContain("state='running'");
    expect(scan).toContain("source_state='scanning'");
    expect(scan).toContain("state='clean'");
    expect(scan).toContain("source_state='available'");
    expect(scan).toContain("state='infected'");
    expect(scan).toContain("source_state='malware_rejected'");
    expect(scan).toContain("state='error'");
    expect(scan).toContain("source_state='scan_error'");
    const enrollment = await src('adapters/enrollment_command_postgres.rs');
    expect(enrollment).toContain('UPDATE billing_enrollments SET pending_plan=$2');
    const admin = await src('adapters/admin_command_postgres.rs');
    expect(admin).toContain('INSERT INTO billing_plans VALUES($1,$2,$3,$4,$5,$6)');
    expect(admin).toContain('INSERT INTO billing_target_assignments');
    const transfer = await src('adapters/evidence_transfer_postgres.rs');
    expect(transfer).toContain('INSERT INTO billing_evidence(id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state)');
    expect(transfer).toContain("'file.quarantined'");
    expect(forecast).toContain('billing_usage_snapshots');
    const rollout = await src('adapters/target_rollout.rs');
    expect(rollout).toContain('FROM billing_target_prices');
    expect(rollout).toContain('billing_target_rated_periods');
  });

  // The adapter-level mirrorInvoice / recordBillingEvidenceReconciliation /
  // reconcileBillingEvidenceStorage writers had zero prod consumers (only
  // integration tests imported them); the application methods and their
  // repository owner kinds stay, reached through drainBilling and the
  // application recordBillingEvidenceReconciliation oracle. The TypeScript evidence scan drain is retired:
  // the jobs sweep calls the native drain route per Holding. The two native
  // page helpers likewise had zero consumers anywhere. The adapter-level
  // stripeWebhook likewise had zero prod consumers: the native beta webhook
  // router mounted in composition is the sole webhook authority, while the
  // application method stays for the beta oracle and owner-service tests.
  it('retires the zero-consumer adapter mirror and reconciliation writers', async () => {
    const jobsAdapter = await src('adapters/billing-jobs.ts');
    const jobsBarrel = await src('public/billing-jobs.ts');
    const attachmentsAdapter = await src('adapters/billing-attachments.ts');
    const attachmentsBarrel = await src('public/billing-attachments.ts');
    expect(jobsAdapter).not.toContain('export const mirrorInvoice=');
    expect(jobsBarrel).not.toContain('mirrorInvoice');
    expect(attachmentsAdapter).not.toContain('export const recordBillingEvidenceReconciliation=');
    expect(attachmentsAdapter).not.toContain('export const reconcileBillingEvidenceStorage=');
    expect(attachmentsBarrel).not.toContain('reconcileBillingEvidenceStorage');
    expect(attachmentsBarrel).not.toContain('recordBillingEvidenceReconciliation');
    const applicationJobs = await src('application/jobs.ts');
    expect(applicationJobs).toContain('async function mirrorInvoice(');
    expect(jobsAdapter).toContain("'mirror_invoice_state'");
    expect(attachmentsAdapter).toContain("'reconciliation_run'");
    expect(attachmentsAdapter).not.toContain('export const drainBillingEvidenceScans');
    expect(attachmentsAdapter).toContain('nativeDrainBillingEvidenceScans');
    const evidenceApplication = await src('application/evidence.ts');
    expect(evidenceApplication).toContain('async function reconcileBillingEvidenceStorage(');
    expect(evidenceApplication).not.toContain('drainBillingEvidenceScans');
    const nativePage = await src('public/native-billing-page.ts');
    expect(nativePage).not.toContain('nativeBillingHoldingId');
    expect(nativePage).not.toContain('nativeBillingOwnedFailure');
    const betaAdapter = await src('adapters/beta-billing.ts');
    const betaBarrel = await src('public/beta-billing.ts');
    expect(betaAdapter).not.toContain('export const stripeWebhook=');
    expect(betaBarrel).not.toContain('stripeWebhook');
    expect(betaBarrel).toContain('billingLink');
    const betaApp = await src('application/beta-billing.ts');
    expect(betaApp).toContain('async function stripeWebhook(');
    expect(betaAdapter).toContain("'beta_enqueue_event'");
  });
});
