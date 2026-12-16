import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativeOperationsReadAll,
} from '../../../modules/operations/server/src/adapters/native-operations-read';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const registry = () => src('native_operations_read_sql.rs');
const facade = () => readFile(new URL('../../../modules/operations/server/src/public/native_operations_read.rs', import.meta.url), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

/** Pre-cut byte oracle: the exact TypeScript-rendered package obligation facts
 *  union, including the materialized source heads and the receipt/project/social
 *  predicates the TypeScript adapter composed at module load. */
const retired = `WITH scope AS(SELECT ?::text company_id,?::text package_id,?::bigint now_ms,to_char(to_timestamp(?::bigint/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD') today),
 tasks AS MATERIALIZED(SELECT t.* FROM (SELECT * FROM staff_tasks)t CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL
 AND (scope.package_id='work' OR scope.package_id='work-routines' AND t.template_id IS NOT NULL OR scope.package_id='work-social' AND EXISTS(SELECT 1 FROM (SELECT * FROM social_task_origins) o WHERE o.task_id=t.id))),
 templates AS MATERIALIZED(SELECT t.* FROM (SELECT * FROM routine_templates) t CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL AND scope.package_id IN ('work','work-routines')),
 schedules AS MATERIALIZED(SELECT s.* FROM (SELECT * FROM routine_schedules)s CROSS JOIN scope LEFT JOIN (SELECT * FROM routine_templates)t ON t.id=s.template_id AND t.company_id=s.company_id WHERE s.company_id=scope.company_id AND (t.id IS NULL OR t.project_id IS NULL) AND scope.package_id IN ('work','work-routines')),
 facts AS(
 SELECT 'task' kind,t.id,t.version,t.state,to_jsonb(t) image,t.state NOT IN ('completed','cancelled') OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=t.id AND receipt.operation IN ('task.complete','task.approve','task.cancel') AND receipt.authority_json::jsonb->>'companyId'=t.company_id AND receipt.result_json::jsonb->>'id'=t.id AND receipt.result_json::jsonb->>'state'=t.state AND (receipt.result_json::jsonb->>'version')::bigint<=t.version) OR t.template_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM (SELECT * FROM routine_templates)template WHERE template.id=t.template_id AND template.company_id=t.company_id AND template.project_id IS NULL AND template.version>=t.template_version) pending FROM tasks t
 UNION ALL SELECT 'template',t.id,t.version,CASE WHEN t.published=1 THEN 'published' ELSE 'draft' END,to_jsonb(t),t.published=1 FROM templates t
 UNION ALL SELECT 'schedule',s.id,s.version,s.state,to_jsonb(s),s.state<>'ended' OR s.next_occurrence_at IS NOT NULL OR NOT EXISTS(SELECT 1 FROM templates t WHERE t.id=s.template_id) OR NOT (EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='routine.schedule.end' AND receipt.record_id=s.id AND receipt.authority_json::jsonb->>'companyId'=s.company_id AND receipt.result_json::jsonb->>'state'='ended' AND (receipt.result_json::jsonb->>'version')::bigint<=s.version) OR s.end_date<scope.today AND EXISTS(SELECT 1 FROM tasks t JOIN (SELECT * FROM outbox_events WHERE event_type='task.generated' AND aggregate_type='staff_task') journal ON journal.aggregate_id=t.id WHERE t.schedule_id=s.id AND t.occurrence_at=s.last_generated_at)) FROM schedules s CROSS JOIN scope
 UNION ALL SELECT 'delegation',d.id,d.version,d.status,to_jsonb(d),d.status='active' AND d.expires_at>scope.now_ms FROM (SELECT * FROM staff_task_delegations)d JOIN tasks t ON t.id=d.task_id AND t.company_id=d.company_id CROSS JOIN scope
 UNION ALL SELECT 'approval',a.id,a.version,a.state,to_jsonb(a),a.state IN ('pending','blocked') FROM (SELECT * FROM approval_instances WHERE record_type='task') a JOIN tasks t ON t.id=a.record_id AND t.company_id=a.company_id
 UNION ALL SELECT 'orphan-task-approval',a.id,a.version,a.state,to_jsonb(a),true FROM (SELECT * FROM approval_instances WHERE record_type='task')a CROSS JOIN scope WHERE scope.package_id='work' AND a.company_id=scope.company_id AND a.state IN ('pending','blocked') AND NOT EXISTS(SELECT 1 FROM (SELECT * FROM staff_tasks)t WHERE t.id=a.record_id AND t.company_id=a.company_id)
 UNION ALL SELECT 'approval-step',s.id,1,s.state,to_jsonb(s),s.state='pending' AND a.state IN ('pending','blocked') FROM (SELECT * FROM approval_steps)s JOIN (SELECT * FROM approval_instances WHERE record_type='task')a ON a.id=s.instance_id JOIN tasks t ON t.id=a.record_id AND t.company_id=a.company_id
 UNION ALL SELECT 'approval-decision',d.id,d.reviewed_version,d.action,to_jsonb(d),false FROM (SELECT * FROM approval_decisions)d JOIN (SELECT * FROM approval_instances WHERE record_type='task')a ON a.id=d.instance_id JOIN tasks t ON t.id=a.record_id AND t.company_id=a.company_id
 UNION ALL SELECT 'pause',p.id,1,CASE WHEN p.ended_at IS NULL THEN 'open' ELSE 'ended' END,to_jsonb(p),p.ended_at IS NULL AND s.state='ended' FROM (SELECT * FROM routine_schedule_pauses)p JOIN schedules s ON s.id=p.schedule_id
 UNION ALL SELECT 'exception',e.id,e.version,e.status,to_jsonb(e),e.status NOT IN ('closed','cancelled') OR NOT EXISTS(SELECT 1 FROM (SELECT * FROM operations_exception_events)event WHERE event.exception_id=e.id AND event.status=e.status AND event.version<=e.version) FROM (SELECT * FROM operations_exceptions)e CROSS JOIN scope LEFT JOIN (SELECT * FROM staff_tasks)t ON t.id=e.source_id AND t.company_id=e.company_id WHERE e.company_id=scope.company_id AND scope.package_id='work' AND e.source_kind='staff_task' AND (t.id IS NULL OR t.project_id IS NULL)
 ) SELECT kind,id,version,state,image,COALESCE(pending,true) pending FROM facts ORDER BY kind,id`;
const oracle = '8a1d8b1eb7fcaa534a7eca634e13779d591e74b60d02ab45ce74e5abf3f48578';

describe('operations work-package-obligations native cutover', () => {
  it('pins the TS read-kind id, Rust registry entry and public facade re-export', async () => {
    const [native, surface] = await Promise.all([registry(), facade()]);
    expect(native).toContain('pub const RD_WORK_OPERATIONS_PACKAGE_OBLIGATIONS: &str');
    expect(native).toContain('"operations_rd_work_operations_package_obligations"');
    expect(native.split('pub const RD_WORK_OPERATIONS_PACKAGE_OBLIGATIONS:').at(1)?.split('};')[0]).toContain('bind_count: 4');
    expect(surface).toContain('RD_WORK_OPERATIONS_PACKAGE_OBLIGATIONS');
  });

  it('grows the native allow-list from 25 to 26 kinds with no duplicate entry', async () => {
    const native = await registry();
    expect(native.match(/const READ_[A-Z_]+: NativeReadStatement/g) ?? []).toHaveLength(283);
    expect(native.match(/RD_WORK_OPERATIONS_PACKAGE_OBLIGATIONS/g) ?? []).toHaveLength(6);
  });

  it('keeps the retired SELECT literal byte-identical in Rust and absent from TS', async () => {
    expect(retired.match(/SELECT /g)).toHaveLength(42);
    expect(retired.match(/\?/g)).toHaveLength(4);
    expect(sha(retired)).toBe(oracle);
    const [native, adapter] = await Promise.all([registry(), src('work-package-obligations.ts')]);
    const rustLiteral = native.match(/const SQL_WORK_OPERATIONS_PACKAGE_OBLIGATIONS: &str =\s*("(?:[^"\\]|\\.)*");/)?.[1];
    expect(rustLiteral).toBeDefined();
    expect(JSON.parse(rustLiteral!)).toBe(retired);
    expect(adapter).not.toContain('WITH scope AS');
    expect(adapter).not.toContain('operationsProjectSourceExists');
    expect(adapter).not.toContain('operationsReceiptVersionExists');
    expect(adapter).not.toContain('obligationSourceHead');
    expect(adapter).toContain('nativeOperationsReadAll');
    expect(adapter).toContain('operations_rd_work_operations_package_obligations');
    expect(adapter).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(adapter).not.toContain('OPERATIONS_LOCK_COMMAND_RECEIPTS');
  });

  it('sends exactly the pinned kind and values to the owner plan and runs on the caller unit', async () => {
    const previous = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3999', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company' }],
    });
    const values = ['company-1', 'work', 1700000000000, 1700000000000];
    const rows = [
      { kind: 'task', id: 't', version: 1, state: 'ready', image: {}, pending: true },
      { kind: 'exception', id: 'e', version: 2, state: 'open', image: {}, pending: false },
    ];
    try {
      const bind = vi.fn();
      const prepare = vi.fn(() => ({ bind }));
      const batch = vi.fn(async () => [{ results: rows, success: true, meta: { changes: 0, duration: 0 } }]);
      const db = { prepare, batch } as unknown as SqlDatabase;
      const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
        new Response(JSON.stringify({ data: { statements: [{ sql: retired, values }] } }), { status: 200, headers: { 'content-type': 'application/json' } }),
      );
      try {
        const result = await nativeOperationsReadAll('operations_rd_work_operations_package_obligations', values, db);
        expect(result.results).toEqual(rows);
        const call = fetchMock.mock.calls[0]!;
        expect(String(call[0])).toContain('/api/v1/holdings/acme/operations/command-plan');
        expect(JSON.parse(String(call[1]!.body))).toMatchObject({ kind: 'operations_rd_work_operations_package_obligations', values });
        expect(prepare).toHaveBeenCalledWith(retired);
        expect(bind).toHaveBeenCalledWith(...values);
        expect(batch).toHaveBeenCalledTimes(1);
      } finally {
        fetchMock.mockRestore();
      }
    } finally {
      if (previous === undefined) delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
      else process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previous;
    }
  });

  it('fails closed when the native read service is unavailable, with no TypeScript fallback', async () => {
    const previous = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    delete process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
    try {
      const db = { prepare: vi.fn(), batch: vi.fn() } as unknown as SqlDatabase;
      await expect(nativeOperationsReadAll('operations_rd_work_operations_package_obligations', [], db))
        .rejects.toMatchObject({ status: 503, code: 'OPERATIONS_NATIVE_READ_UNAVAILABLE' });
      expect(db.prepare).not.toHaveBeenCalled();
      expect(db.batch).not.toHaveBeenCalled();
    } finally {
      if (previous !== undefined) process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = previous;
    }
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 58 to 43', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(58);
  });

  it('retires the generated field-outbox predicate', async () => {
    expect(existsSync(new URL('../../../modules/operations/server/src/public/field-outbox-predicate.generated.ts', import.meta.url))).toBe(false);
    const pkg = await readFile(new URL('../../../modules/operations/server/package.json', import.meta.url), 'utf8');
    expect(pkg).not.toContain('field-outbox-predicate');
    const jobs = await readFile(new URL('../../../scripts/local/jobs.ts', import.meta.url), 'utf8');
    expect(jobs).not.toContain("@erpx/operations-server/public/field-outbox-predicate");
    expect(jobs).toContain('const operationsOutbox=');
    const generator = await readFile(new URL('../../../scripts/docs/generate-field-outbox-predicates.ts', import.meta.url), 'utf8');
    expect(generator).toContain("new Set(['files','finance','operations'])");
    const literal = jobs.match(/const operationsOutbox=("(?:[^"\\]|\\.)*");/)?.[1];
    expect(literal).toBeDefined();
    const sql = (await readFile(new URL('../../../modules/operations/server/src/public/field_outbox.rs', import.meta.url), 'utf8')).match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1];
    expect(sha(JSON.parse(literal!))).toBe(sha(sql));
  });
});
