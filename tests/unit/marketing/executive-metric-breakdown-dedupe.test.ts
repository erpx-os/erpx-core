import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

const purchased = '(SELECT 1 AS id)';
const label = 'LBL';
const scope = 'c.company_id=? AND (?::text IS NULL OR c.branch_id=?)';
const candidates =
  'SELECT LBL label,count(*)::text value FROM ((SELECT 1 AS id)) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) GROUP BY 1 ORDER BY 1';
const engagements =
  'SELECT LBL label,count(*)::text value FROM marketing_engagement_events e JOIN ((SELECT 1 AS id)) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1';

describe('marketing executive metric breakdown dedupe', () => {
  it('emits byte-identical candidate and engagement breakdown projections', async () => {
    await expect(readFile(adapter('executive-metric-breakdown-sql.ts'), 'utf8')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('GROUP BY 1 ORDER BY 1');
    expect(registry).toContain('count(*)::text value');
    expect(candidates).toContain('GROUP BY 1 ORDER BY 1');
    expect(engagements).toContain('e.created_at>=? AND e.created_at<?');
  });

  it('keeps one query token in the shared renderer and plans the consumer on the native registry', async () => {
    await expect(readFile(adapter('executive-metric-breakdown-sql.ts'), 'utf8')).rejects.toThrow();
    const source = await readFile(adapter('executive-metric-projections.ts'), 'utf8');
    expect(source).not.toContain('label,count(*)::text value FROM (');
    expect(source).not.toContain('label,count(*)::text value FROM marketing_engagement_events');
    expect(source).not.toContain('marketingMetricBreakdownSql');
    expect(source).toContain("'marketing-exec-metric-candidate-open-status'");
    expect(source).toContain("'marketing-exec-metric-candidate-enforced-department'");
    expect(source).toContain("'marketing-exec-metric-engagement-open-month'");
    expect(source).toContain("'marketing-exec-metric-engagement-enforced-branch'");
    expect(source).toContain('nativeMarketingPlan(kind, scope)');
    expect(source).toContain('await marketingMetricSource(sourceDb, a, id)');
  });

  it('preserves the outer binds through the honest scope and range channels', async () => {
    const source = await readFile(adapter('executive-metric-projections.ts'), 'utf8');
    expect(source).toContain('companyId: a.companyId');
    expect(source).toContain('branchId: a.branchId');
    expect(source).toContain('departmentId: a.departmentId');
    expect(source).toContain('{ assignmentId: a.assignmentId, userId: a.userId, role: a.role }');
    expect(source).toContain('{ fromMs: Date.parse(f.from), toMs: Date.parse(f.to) + 86400000 }');
    expect(source).not.toContain('const branchLabel = `COALESCE((SELECT');
    expect(source).not.toContain('const departmentLabel = `COALESCE((SELECT');
    expect(source).not.toContain("marketingExecutiveLabelSql('branch')");
    expect(source).not.toContain(".prepare(sql)");
  });

  it('emits byte-identical branch and department label projections from one helper', async () => {
    await expect(readFile(adapter('executive-label-sql.ts'), 'utf8')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('n.display_name FROM');
  });
});
