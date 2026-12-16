/**
 * Drives the native `staff_task_alert_worker::run_once` (platform/composition)
 * on the caller's leased database via the
 * `rust-staff-task-alert-worker.rs` example, mirroring
 * `run_once(pool.raw(), now)` in rust-staff-task-alert-postgres.test.rs.
 * The TS application fallback is deleted; NODE_ENV and package-enforcement
 * env reach the worker through the child process environment.
 */
import { execFile } from 'node:child_process';
import { join } from 'node:path';
import { promisify } from 'node:util';
import type { PostgresDatabase } from '@erpx/platform-runtime-server/adapters/runtime/postgres';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

export type StaffTaskAlertResult = { dueSoon: number; overdue: number };

const run = promisify(execFile);
const binary = join(
  process.env.CARGO_TARGET_DIR ?? join(process.cwd(), 'target'),
  'debug/examples/staff_task_alert_worker_fixture',
);
let build: Promise<unknown> | undefined;

async function ensureBuilt(): Promise<void> {
  build ??= run(
    'cargo',
    ['build', '--locked', '-p', 'erpx-platform-composition', '--example', 'staff_task_alert_worker_fixture'],
    { cwd: process.cwd(), env: process.env, maxBuffer: 10 * 1024 * 1024 },
  );
  try {
    await build;
  } catch (error) {
    build = undefined;
    const stderr = (error as { stderr?: unknown })?.stderr;
    throw new Error(
      `STAFF_TASK_ALERT_NATIVE_BUILD_FAILED: ${typeof stderr === 'string' ? stderr.slice(-2000) : String(error)}`,
    );
  }
}

function coded(code: string, message: string): Error & { code: string } {
  return Object.assign(new Error(message), { code });
}

export async function escalateStaffTasks(
  db: SqlDatabase,
  now = Date.now(),
  warningWindowMs = 86_400_000,
): Promise<StaffTaskAlertResult> {
  if (warningWindowMs !== 86_400_000)
    throw coded(
      'STAFF_TASK_ALERT_WARNING_WINDOW_UNSUPPORTED',
      'The native staff_task_alert_worker fixes the warning window at 86400000ms.',
    );
  const connectionString = (db as PostgresDatabase).pool?.options?.connectionString;
  if (typeof connectionString !== 'string' || !connectionString)
    throw coded(
      'STAFF_TASK_ALERT_NATIVE_DATABASE_REQUIRED',
      'escalateStaffTasks requires a PostgresDatabase with a connection string.',
    );
  await ensureBuilt();
  try {
    const { stdout } = await run(binary, [], {
      cwd: process.cwd(),
      env: {
        ...process.env,
        ERPX_STAFF_TASK_ALERT_DATABASE_URL: connectionString,
        ERPX_STAFF_TASK_ALERT_NOW: String(now),
      },
      maxBuffer: 1024 * 1024,
    });
    const result = JSON.parse(stdout) as StaffTaskAlertResult;
    return { dueSoon: Number(result.dueSoon), overdue: Number(result.overdue) };
  } catch (error) {
    const stderr = (error as { stderr?: unknown })?.stderr;
    if (typeof stderr === 'string') {
      try {
        const shaped = JSON.parse(stderr.trim().split('\n').at(-1) ?? '') as { code: string; message: string };
        if (shaped.code) throw coded(shaped.code, shaped.message);
      } catch (shapedError) {
        if ((shapedError as { code?: unknown })?.code) throw shapedError;
      }
    }
    throw error;
  }
}
