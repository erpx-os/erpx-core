/**
 * FIXTURE-ONLY ORACLE — retained pre-cutover department-head upsert.
 * Production now routes department-head assignment through the native
 * Operations staff-settings command. This copy seeds the settled
 * `department_heads` row for tests that only need that state; the old
 * effect never stored its reason and neither does this fixture.
 */
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

export async function setDepartmentHead(
  db: SqlDatabase,
  companyId: string,
  departmentId: string,
  personId: string,
  expectedVersion: number,
  updatedBy: string,
): Promise<void> {
  const now = Date.now();
  await db.prepare(
    "INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT(department_id) DO UPDATE SET person_id=excluded.person_id,version=excluded.version,updated_by=excluded.updated_by,updated_at=excluded.updated_at",
  ).bind(departmentId, companyId, personId, expectedVersion + 1, updatedBy, now).run();
}
