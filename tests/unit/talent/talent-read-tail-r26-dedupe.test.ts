import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/talent/server/src/adapters/executive-evidence-sources.ts', import.meta.url);
const registryFile = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

// r26 owned the shared evidence-page head. Both pages planned their exact
// statement in the native registry; lane 892 cut the evidence search over
// to the mounted native evidence router, which executes the same
// open/enforced x query/cursor variants owner-side and returns rows. The
// TS renderer and the plan transport are both retired here.
const kinds = [
  'talent_rd_exec_evidence_open_requisitions_open_default',
  'talent_rd_exec_evidence_open_requisitions_open_cursor',
  'talent_rd_exec_evidence_open_requisitions_open_query',
  'talent_rd_exec_evidence_open_requisitions_open_query_cursor',
  'talent_rd_exec_evidence_open_requisitions_enforced_default',
  'talent_rd_exec_evidence_open_requisitions_enforced_cursor',
  'talent_rd_exec_evidence_open_requisitions_enforced_query',
  'talent_rd_exec_evidence_open_requisitions_enforced_query_cursor',
  'talent_rd_exec_evidence_application_stage_counts_open_default',
  'talent_rd_exec_evidence_application_stage_counts_open_cursor',
  'talent_rd_exec_evidence_application_stage_counts_open_query',
  'talent_rd_exec_evidence_application_stage_counts_open_query_cursor',
  'talent_rd_exec_evidence_application_stage_counts_enforced_default',
  'talent_rd_exec_evidence_application_stage_counts_enforced_cursor',
  'talent_rd_exec_evidence_application_stage_counts_enforced_query',
  'talent_rd_exec_evidence_application_stage_counts_enforced_query_cursor',
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('talent read-tail r26 evidence page family native retirement', () => {
  it('retires the TS renderer and routes the search through the native route', async () => {
    const text = await readFile(file, 'utf8');
    expect(text).not.toContain('evidenceSelect');
    expect(text).not.toContain('selectProjection');
    expect(text).not.toMatch(/SELECT r\.id,r\.job_title,r\.target_start_date/);
    expect(text).not.toMatch(/SELECT a\.id,a\.requisition_id,a\.status/);
    expect(text).not.toContain('nativeTalentReadAll');
    expect(text).not.toContain('nativeTalentPlan');
    expect(text).not.toContain('talentMetricSourceFromNative');
    expect(text).not.toContain('talent_rd_exec_evidence');
    expect(text).toContain('nativeTalentEvidenceSearch');
    expect(text).toContain('from "./native-talent-exec"');
  });

  it('registers all sixteen byte-exact native evidence plans', async () => {
    const registry = await readFile(registryFile, 'utf8');
    for (const kind of kinds) {
      expect(registry, kind).toContain(`&str = "${kind}"`);
      expect(registry, kind).toContain('talent_metric_owned');
    }
    expect(registry).toContain('assert_eq!(STATEMENTS.len(), 91)');
    // Byte-exact heads of the two open default plans.
    expect(registry).toContain('SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id\n      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=?');
    expect(registry).toContain('SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id\n      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id');
  });

  it('keeps the source consumer contract with semantic inputs only', async () => {
    const text = await readFile(file, 'utf8');
    for (const ref of [
      'export function executiveEvidenceSources',
      'metric: input.metric',
      'limit: input.limit',
      'utcRange(input.filters)',
    ]) expect(text, ref).toContain(ref);
    expect(text).not.toContain('talentMetricSourceFromNative');
    expect(text).not.toContain('[...values, input.limit + 1]');
    expect(text).not.toContain('values.push(range.from, range.toExclusive)');
    expect(text).not.toMatch(/LOCK TABLE|FOR\s+UPDATE|FOR\s+SHARE|INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|pg_advisory/i);
  });

  it('lowers the talent owner SELECT KPI strictly below the recorded 53 r25 baseline', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
