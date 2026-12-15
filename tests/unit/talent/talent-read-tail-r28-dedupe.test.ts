import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/talent/server/src/adapters/native-metric-gate.ts', import.meta.url);
const retired = new URL('../../../modules/talent/server/src/adapters/metric-purchases.ts', import.meta.url);
const util = new URL('../../../modules/talent/server/src/adapters/talent-read-tail-r32-sources.ts', import.meta.url);
const rust = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

// Exact pre-dedupe emitted SQL (r27 baseline, BEFORE=51). Both metric source
// rows are owner-local literals, so the pinned strings are stable.
const REQUISITIONS = `SELECT * FROM talent_requisitions`;
const APPLICATIONS = `SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id`;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}
// The TS rows ternary is deleted: the retired metric-purchases gate no
// longer composes SQL (its returned sql had no consumer; both exec callers
// execute the native RD_EXEC_* kinds and read only source.args). The gate
// itself is now native-metric-gate.ts over the RD_METRIC_HISTORY plan.

describe('talent read-tail r28 metric source-row family dedupe', () => {
  it('retires the r32 helper and the TS metric SQL; native kinds own both source rows', async () => {
    const t = await readFile(file, 'utf8');
    // talentSourceRows and the talentMetricSource sql composition retired:
    // the native RD_EXEC_METRIC_* / RD_EXEC_EVIDENCE_* statements own the
    // same two source rows, clock, assignment reads and purchase predicate.
    expect(existsSync(util)).toBe(false);
    expect(existsSync(retired)).toBe(false);
    expect(t.split('talentSourceRows').length - 1).toBe(0);
    expect(t.split('${selectProjection(').length - 1).toBe(0);
    expect(t).not.toContain("from './talent-read-tail-r37-sources'");
    expect(t).not.toContain('talentClockCte');
    expect(t).not.toContain('FROM talent_requisitions');
    const rustText = await readFile(rust, 'utf8');
    expect(rustText).toContain(REQUISITIONS);
    expect(rustText).toContain(APPLICATIONS);
    expect(rustText).toContain("SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id");
  });

  it('retires the metric source gate now that the native route runs it', async () => {
    const t = await readFile(file, 'utf8');
    // Lane 892: talentMetricSourceFromNative deleted. The mounted native
    // evidence router runs the same authority/history witnesses and the
    // METRIC_UNSUPPORTED / METRIC_SOURCE_UNAVAILABLE codes owner-side;
    // this file keeps only the history-access verdict for the catalogue.
    for (const ref of [
      'talentMetricSourceFromNative',
      'METRIC_UNSUPPORTED',
      'verdict.mode==="enforced"?[actor.assignmentId',
    ]) expect(t, ref).not.toContain(ref);
    // r10w30: the verdict probes the mounted metric-rows route, which runs
    // the authority/history witnesses owner-side; the refusal code is the
    // only owner vocabulary left in TS and maps to a per-metric false.
    expect(t).toContain('METRIC_SOURCE_UNAVAILABLE');
    expect(t).toContain('/talent/executive-metrics/');
    expect(t).not.toContain('talent_rd_metric_history');
    expect(t).not.toContain('nativeTalentPlan');
    expect(t).not.toContain('{sql:');
    expect(t).not.toMatch(/LOCK TABLE|FOR\s+UPDATE|FOR\s+SHARE|INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|pg_advisory/i);
  });

  it('keeps source consumers, purchase gates and locks unchanged', async () => {
    const text = await readFile(file, 'utf8');
    expect(text).toContain('export async function talentMetricHistoryAccessFromNative');
    expect(text).not.toContain('export async function talentMetricSourceFromNative');
    expect(text).not.toContain('export async function talentMetricHistoryAccess(');
    expect(text).not.toContain('export async function talentMetricSource(');
    expect(text).not.toContain('readPurchasedAccesses');
    expect(text).not.toContain('purchasedCapabilityPredicate("talent_metric_owned.company_id"');
    expect(text).not.toContain('assignmentReadSql("talent_metric_owned","records.read")');
    expect(text).not.toContain('assignmentReadSql("talent_metric_owned","records.review")');
    expect(text).not.toMatch(/LOCK TABLE|FOR\s+UPDATE|FOR\s+SHARE|INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|pg_advisory/i);
  });

  it('re-pins the talent owner SELECT KPI strictly below BEFORE=48 to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
