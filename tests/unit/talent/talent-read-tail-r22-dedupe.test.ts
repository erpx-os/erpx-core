import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const file = new URL('../../../modules/records/server/src/adapters/records.ts', import.meta.url);
const util = new URL('../../../modules/talent/server/src/adapters/talent-read-tail-r32-sources.ts', import.meta.url);
const rust = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const recordsRust = new URL('../../../modules/records/server/src/adapters/talent_record_scope.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

// Exact pre-dedupe emitted SQL (r21 baseline). The five Recruitment owner
// source rows are all owner-local literals, so the pinned string is stable.
// The TS `sources` template is deleted: the union is now owned byte-identical
// by the Records native fragment (`TALENT_SOURCES_SQL`) and wrapped by the
// Talent-native `RD_WORKSPACE_RECORD_SOURCE` point read.
const EXPECTED_SOURCES = `SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r
 UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c
 UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id`;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}
// The TS `sources` template and its `evaluate` rendering are deleted:
// no TS fragment remains to render (see r28 precedent).

describe('talent read-tail r22 source-row family dedupe', () => {
  it('retires the r32 helper and the TS sources template; native kinds own all five rows', async () => {
    const t = await readFile(file, 'utf8');
    // talentSourceRows and the TS sources template retired: the native
    // RD_WORKSPACE_RECORD_SOURCE statement and the Records native fragment
    // own the same five-row union.
    expect(existsSync(util)).toBe(false);
    expect(t.split('talentSourceRows').length - 1).toBe(0);
    expect(t.split('${selectProjection(').length - 1).toBe(0);
    expect(t).not.toContain("from './talent-read-tail-r37-sources'");
    expect(t).not.toContain('const sources=');
    expect(t).not.toContain('FROM talent_requisitions');
    const rustText = await readFile(rust, 'utf8');
    for (const line of EXPECTED_SOURCES.split('\n')) expect(rustText).toContain(line.trim());
    expect(rustText).toContain('sql: SQL_RD_WORKSPACE_RECORD_SOURCE,');
    expect(rustText).toContain('bind_count: 1,');
  });

  it('keeps the five-row union byte-identical in the Records native fragment', async () => {
    const t = await readFile(file, 'utf8');
    expect(t.split('const sources=').length - 1).toBe(0);
    const recordsText = await readFile(recordsRust, 'utf8');
    expect(recordsText).toContain(`const TALENT_SOURCES_SQL: &str = r#"${EXPECTED_SOURCES}"#;`);
    const rustText = await readFile(rust, 'utf8');
    for (const line of EXPECTED_SOURCES.split('\n')) expect(rustText).toContain(line.trim());
  });

  it('keeps source consumers and locks unchanged', async () => {
    const text = await readFile(file, 'utf8');
    // Current reality (step-8 Set A): records.ts is only the 2-line shim
    // re-exporting native-records-operation; the TS talent point read and
    // its require chain are deleted from TS. The point read is Rust-owned
    // via the records_rd_talent_workspace_record_source kind in the
    // Records talent scope, consumed by the composition talent gate.
    expect(text).toContain("export { getRecord, searchReferences } from './native-records-operation';");
    expect(text).not.toContain('nativeRecordsReadFirst<{ capability: string; company_id: string }>(RECORDS_RD_TALENT_WORKSPACE_RECORD_SOURCE, [id], actor.companyId, database)');
    expect(text).not.toContain('async function requireTalentWorkspaceRecordRead(database: SqlDatabase, actor: WorkContext, moduleId: string, id: string)');
    expect(text).not.toContain('await requireTalentWorkspaceRecordRead(database,actor,moduleId,id);');
    const scopeText = await readFile(recordsRust, 'utf8');
    for (const ref of [
      'RD_TALENT_WORKSPACE_RECORD_SOURCE',
      '"records_rd_talent_workspace_record_source"',
      'RD_TALENT_WORKSPACE_RECORD_READ',
      '"records_rd_talent_workspace_record_read_unpermitted"',
      'pub fn talent_workspace_record_source_sql()',
      'pub fn talent_workspace_record_read_sql(',
      'TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT: usize = 1',
      'TALENT_WORKSPACE_RECORD_READ_BIND_COUNT: usize = 10',
    ]) expect(scopeText, ref).toContain(ref);
    const composition = await readFile(new URL('../../../platform/composition/src/records.rs', import.meta.url), 'utf8');
    for (const ref of [
      'async fn talent_point_gate(',
      'let probe_sql = renumber(&talent_workspace_record_source_sql());',
      'let read_sql = renumber(&talent_workspace_record_read_sql(&scope_actor, permitted));',
      '"TALENT_SOURCE_NOT_FOUND"',
      // F1 successor finance gate: history denial, finance.read, lock probe.
      'async fn finance_record_gate(',
      'finance_purchase_denial(pool, clock, actor, module_id).await?',
      '"finance.accounting"',
      '"finance.read"',
      'FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS',
      '"FINANCE_ACCESS_CHANGED"',
    ]) expect(composition, ref).toContain(ref);
    // TS operation: no talent require chain; F1 finance history gate is
    // Rust-owned, row read carries the actor context, talent search scope intact.
    const operation = await readFile(new URL('../../../modules/records/server/src/adapters/native-records-operation.ts', import.meta.url), 'utf8');
    expect(operation).not.toContain('requireTalentWorkspaceRecordRead');
    expect(operation).not.toContain('requireFinanceWorkspaceHistory');
    expect(operation).toContain("nativeRecordsReadFirst<RecordRow>(kind,[moduleId,id,...args],selection.companyId,database,undefined,actor?{userId:actor.userId,assignmentId:actor.assignmentId,");
    expect(operation).toContain('talent=actor?await talentScope(database,actor):{where:"TRUE",args:[]}');
    expect(operation).toContain("nativeRecordsTalentSourceFragment(permitted ? 'records_frag_talent_source_records' : 'records_frag_talent_source_records_unpermitted', [actor.companyId, actor.branchId, actor.departmentId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role], actor.companyId)");
    expect(existsSync(new URL('../../../modules/talent/server/src/adapters/record-purchases.ts', import.meta.url))).toBe(false);
    // The list-scope export and its TS SQL fragments are deleted; the
    // Records/Collaboration consumers resolve the native fragment kinds.
    expect(text.split('talentSourceReadScope').length - 1).toBe(0);
    expect(text).not.toContain('export async function talentSourceReadScope');
    expect(text).not.toContain('SELECT 1 FROM (${sources}) talent_source CROSS JOIN ${talentActorScopeCte} talent_viewer');
    expect(text).not.toContain('SELECT 1 FROM (${sources}) actual_talent_source WHERE actual_talent_source.id=');
    expect(text).not.toContain('talent_source CROSS JOIN ${talentActorScopeCte} talent_viewer');
    expect(text).not.toContain('actual_talent_source WHERE actual_talent_source.id=');
    expect(text).not.toContain('currentSource');
    expect(text).not.toContain('talentSourceSubqueryExists');
    expect(text).not.toContain('talent-read-tail-r41-sources');
    expect(text).not.toMatch(/LOCK TABLE|FOR\s+UPDATE|FOR\s+SHARE|INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|pg_advisory/i);
  });

  it('re-pins the talent owner SELECT KPI to the current count 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
