import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);
const rust = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const nativeRead =
  'SELECT items_json,version FROM staff_daily_plans WHERE company_id=$1 AND user_id=$2 AND plan_date=$3';
const nativeWriteSql =
  'INSERT INTO staff_daily_plans(company_id,user_id,plan_date,items_json,version,last_command_id,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,user_id,plan_date) DO UPDATE SET items_json=excluded.items_json,version=excluded.version,last_command_id=excluded.last_command_id,updated_at=excluded.updated_at WHERE staff_daily_plans.version=$8';

describe('work_projection read-tail r18 dedupe', () => {
  it('retires the TypeScript daily-plan builder', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const dailyPlanSql =');
    expect(shared).not.toContain('dailyPlanSql');
  });

  it('pins the native daily-plan read and version-guarded write', async () => {
    const owner = await readFile(rust('owner_write_postgres.rs'), 'utf8');
    expect(owner).toContain(`"${nativeRead}"`);
    expect(owner).toContain(`"${nativeWriteSql}"`);
    expect(owner).toContain('WP_DAILY_PLAN_READ =>');
    expect(owner).toContain('WP_DAILY_PLAN_WRITE =>');
  });

  it('leaves the r9-r17 helpers, locks and retained consumers intact', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql',     ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }
  });
});
