import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('operations read-tail r61 jsonb image head retirement', () => {
  it('keeps both jsonb image heads in the native Rust successors', async () => {
    const rust = await src('native_operations_read_sql.rs');
    expect(rust).toContain('pub const RD_TASK_ATTACHMENT_IMAGE');
    expect(rust).toContain(`SELECT jsonb_build_object('task',to_jsonb(t),'project',project.image,`);
    expect(rust).toContain('pub const RD_WORK_TASK_REFERENCES_IMAGE');
    expect(rust).toContain(`SELECT jsonb_build_object('template',`);
  });

  it('routes both family files through native reads without the retired head', async () => {
    const [attachment, purchases] = await Promise.all([
      src('task-attachment-read.ts'), src('work-task-purchases.ts'),
    ]);
    expect(attachment).toContain('operations_rd_task_attachment_image');
    expect(attachment).not.toContain('operationsJsonbImageHead');
    expect(purchases).not.toContain('operations_rd_work_task_references_image');
    expect(purchases).not.toContain('withWorkTaskPurchasedCommand');
    expect(purchases).not.toContain('operationsJsonbImageHead');
    for (const text of [attachment, purchases]) expect(text).not.toContain("`SELECT jsonb_build_object('");
    expect(attachment.match(/SELECT jsonb_build_object/g) ?? []).toHaveLength(0);
    expect(purchases.match(/SELECT jsonb_build_object/g) ?? []).toHaveLength(0);
  });

  it('retires prior r53/r56 helpers and leaves viewer clock, native reads, locks and r55/r58/r59/r60 untouched', async () => {
    const [scope, native, locks, r55, r58] = await Promise.all([
      src('workforce-actor-scope-source.ts'), src('native-operations-read.ts'),
      src('project-source-locks.ts'),
      src('read-tail-r55-sources.ts'),
      src('read-tail-r58-sources.ts'),
    ]);
    // TS splicer files are deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    await expect(src('read-tail-r56-sources.ts')).rejects.toThrow();
    await expect(src('operations-alias-select-all.ts')).rejects.toThrow();
    expect(scope).toContain('operationsPurchasedActorScopeClockExists');
    expect(scope).not.toContain('OPERATIONS_VIEWER_CLOCK_SQL');
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
    expect(r55).toContain('OPERATIONS_EXISTS_HEAD');
    expect(r58).toContain('wrapped = true');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 63 to 62', async () => {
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
    expect(total).toBeLessThan(63);
  });
});
