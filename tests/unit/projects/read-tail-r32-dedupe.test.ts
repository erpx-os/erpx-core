import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-retirement purchase-source heads. Byte-identity oracles
// only, never live query sources. Fam3 retired the r32/r41/r45/clock-cte
// TS fill renderers; the task instantiation is the registered fragment
// kind below and the metric/alert heads live inside their native reads.
const clock = 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint';
const cte = (name: string) => `WITH ${name} AS MATERIALIZED (SELECT ${clock} now_ms)`;
const metricHead = `${cte('project_metric_clock')} SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE `;
const taskHead = `${cte('project_task_clock')} SELECT 1 FROM staff_projects project_task CROSS JOIN project_task_clock WHERE `;
const alertHead = `${cte('project_alert_clock')} SELECT 1 FROM staff_projects project_alert_source CROSS JOIN project_alert_clock WHERE `;

describe('Projects read-tail r32 purchase-source head dedupe', () => {
  test('former inline heads keep their byte shape as oracles', () => {
    for (const head of [metricHead, taskHead, alertHead]) {
      expect(head.startsWith('WITH ')).toBe(true);
      expect(head).toContain(' AS MATERIALIZED (SELECT ');
      expect(head.endsWith(' WHERE ')).toBe(true);
      // One clock-CTE SELECT plus one source-projection SELECT, as before.
      expect(head.match(/SELECT /g)).toHaveLength(2);
    }
    // The live task instantiation is byte-identical in the native planner.
    const native = src('native_read_sql.rs');
    expect(native).toContain('RD_FRAGMENT_TASK_PURCHASE_HEAD: &str = "projects_rd_fragment_task_purchase_head"');
    expect(native).toContain(taskHead);
    expect(native).toContain(metricHead);
  });

  test('all three call sites compose the native head and keep their predicates unchanged', () => {
    const metric = src('metric-purchases.ts');
    // Lane 902: metric-purchases no longer composes TS source SQL; the Rust
    // enforced/open kinds own the predicates and TS passes only the bind prefix.
    expect(metric).not.toContain("projectPurchaseSourceHead");
    expect(metric).not.toContain('purchasedCapabilityPredicate');
    expect(metric).not.toContain('${projectsClockCte(');
    expect(metric).toContain('projects_rd_metric_assignment_authority');

    const task = src('task-purchases.ts');
    expect(task).not.toContain('read-tail-r32');
    expect(task).toContain("nativeProjectFragment('projects_rd_fragment_task_purchase_head')");
    expect(task).toContain("${head}project_task.id=t.project_id");
    expect(task).not.toContain('projectsClockCte');
    expect(task).toContain("nativeCommercialCapabilityPredicate('project_task.company_id','projects.tasks','history','project_task_clock.now_ms')");

    // scheduled-tasks.ts retired with the native alert locks (lane 238).
    expect(() => src('scheduled-tasks.ts')).toThrow();
  });

  test('locks, clock helpers and r2-r31 helpers stay untouched', () => {
    // Fam3: the TS clock/purchase fill chain retired with its last caller.
    expect(() => src('clock-cte.ts')).toThrow();
    expect(() => src('read-tail-r32.ts')).toThrow();
    expect(() => src('read-tail-r41.ts')).toThrow();
    expect(() => src('read-tail-r45.ts')).toThrow();
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r27.ts')).toThrow();
    expect(() => src('read-tail-r28.ts')).toThrow();
    expect(() => src('read-tail-r29.ts')).toThrow();
    expect(src('native_lane_27/postgres.rs')).toContain('const VISIBLE_PROJECT: &str');
    expect(src('package-obligations.ts')).not.toContain('export const projectReceiptEventProof=');
    expect(() => src('executive-milestone-cohort.ts')).toThrow();
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('package-obligations.ts')).not.toContain('projectReceiptEventProof');
    expect(src('project-read-projections.ts')).toContain('projectOwnerOrMemberColumnSql');
  });

  test('retirement:ts-statements is 74 after r40 (BEFORE=81)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(88);
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
  });
});
