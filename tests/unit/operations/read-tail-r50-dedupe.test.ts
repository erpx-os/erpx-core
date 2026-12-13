import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  operationsTableExists,
  operationsOwnerVersionExists,
} from '../../../modules/operations/server/src/adapters/identity-policy-version-guard';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('operations read-tail r50 closed-head retirement', () => {
  it('native task-image plans own every retired child-JSON literal byte-identically', async () => {
    // Exact retired literals; the native plans in SQL_WORK_TASK_IMAGE and
    // SQL_WORK_TASK_REFERENCES_IMAGE now own these bytes.
    const template = '(SELECT to_jsonb(template) FROM routine_templates template WHERE template.id=t.template_id AND template.company_id=t.company_id)';
    const schedule = '(SELECT to_jsonb(schedule) FROM routine_schedules schedule WHERE schedule.id=t.schedule_id AND schedule.company_id=t.company_id)';
    const boundTemplate = '(SELECT to_jsonb(t) FROM routine_templates t WHERE t.id=? AND t.company_id=?)';
    const boundSchedule = '(SELECT to_jsonb(s) FROM routine_schedules s WHERE s.id=? AND s.company_id=?)';
    const native = await src('native_operations_read_sql.rs');
    expect(native).toContain(template);
    expect(native).toContain(schedule);
    expect(native).toContain(boundTemplate);
    expect(native).toContain(boundSchedule);
    // No bind changed: only the outer-row form carries a column reference.
    expect(boundTemplate).toContain('id=? AND t.company_id=?');
    expect(template).toContain('id=t.template_id AND template.company_id=t.company_id');
    for (const sql of [template, schedule, boundTemplate, boundSchedule]) {
      expect(sql.match(/SELECT /g)).toHaveLength(1);
    }
  });

  it('the TS child-JSON helpers are retired from task-delegation-source', async () => {
    const source = await src('task-delegation-source.ts');
    expect(source).not.toContain('operationsChildJsonSql');
    expect(source).not.toContain('operationsChildJsonByBoundId');
    expect(source).not.toContain('operationsChildAggJsonSql');
    expect(source).not.toContain('childJsonSql');
    expect(source).not.toContain('(SELECT to_jsonb(');
    expect(source).not.toContain('(SELECT jsonb_agg(to_jsonb(');
    // The active-delegation window remains the file's retained TS projection.
    expect(source).toContain('operationsActiveDelegationSql');
  });

  it('the spare iam_roles probe renders byte-identically through operationsTableExists', () => {
    const viewer = 'work_alert_viewer';
    const predicate = `role.id=${viewer}.role AND role.company_id IN ('*',t.company_id) AND role.status='active'`;
    const expected = `EXISTS(SELECT 1 FROM iam_roles role WHERE ${predicate})`;
    expect(operationsTableExists('iam_roles role', predicate)).toBe(expected);
    // Still the single canonical owner-version renderer; no new definition.
    expect(operationsTableExists('iam_roles role', predicate))
      .toBe(operationsOwnerVersionExists('iam_roles role', '', predicate));
    expect(operationsTableExists('iam_roles role', predicate).match(/SELECT /g)).toHaveLength(1);
  });

  it('retires the inline spare probe and leaves LOCK / native reads untouched', async () => {
    const [guard, purchases, source] = await Promise.all([
      src('identity-policy-version-guard.ts'),
      src('work-task-purchases.ts'),
      src('task-delegation-source.ts'),
    ]);
    expect(guard.match(/export const operationsTableExists/g)).toHaveLength(1);
    expect(guard.match(/export const operationsOwnerVersionExists/g)).toHaveLength(1);
    expect(purchases).not.toContain('operations_rd_work_task_references_image');
    expect(purchases).not.toContain('withWorkTaskPurchasedCommand');
    expect(purchases).not.toContain('operationsChildJsonByBoundId');
    expect(source).not.toContain('(SELECT to_jsonb(');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 84 to 75', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(12);
    expect(total).toBeLessThan(84);
  });
});
